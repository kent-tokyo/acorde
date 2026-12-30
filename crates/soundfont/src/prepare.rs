//! Rebuild a SoundFont for the full synthesizer: keep only the samples the requested
//! presets use, decode SF3 (Ogg/Vorbis) streams, and optionally oversample them by two.
//!
//! The synthesizer interpolates linearly, which dulls high notes and adds aliasing.
//! Playing windowed-sinc oversampled data moves those errors far above the audible band
//! without any cost at render time.

use std::collections::{BTreeMap, BTreeSet};

use crate::reeds::{self, Patches};
use crate::{Error, MAX_DECODED_FRAMES};

/// Total decoded frames (after oversampling) a rebuilt SoundFont may hold: 256 MiB of PCM16.
pub(crate) const MAX_PREPARED_FRAMES: usize = 128 * 1024 * 1024;

const PHDR: usize = 38;
const BAG: usize = 4;
const GEN: usize = 4;
const INST: usize = 22;
const SHDR: usize = 46;
const MOD: usize = 10;
/// Modulators one zone may hold, global ones included.
const MAX_MODULATORS: usize = 64;
/// Zero frames the SF2 format requires after every sample.
const GUARD: usize = 46;
/// Generator ids.
const INSTRUMENT: u16 = 41;
const KEY_RANGE: u16 = 43;
const VEL_RANGE: u16 = 44;
const INITIAL_ATTENUATION: u16 = 48;
const SAMPLE_ID: u16 = 53;
const ADDRESS_OFFSETS: [u16; 8] = [0, 1, 2, 3, 4, 12, 45, 50];
/// Generators a preset zone cannot shift.
const INSTRUMENT_ONLY: [u16; 14] = [0, 1, 2, 3, 4, 12, 45, 46, 47, 50, 53, 54, 57, 58];
/// Flag in the sample type of an SF3 compressed sample.
const COMPRESSED: u16 = 0x10;
/// Modulator source "note-on velocity, concave, falling", and the amount of the default
/// modulator from it to attenuation, which the synthesizer already applies.
const DEFAULT_VELOCITY_SOURCE: u16 = 0x0502;
const DEFAULT_VELOCITY_ATTENUATION: f32 = 960.0;
/// The synthesizer scales the attenuation generator by this before applying it.
const ATTENUATION_SCALE: f32 = 0.4;
/// Most records a 16-bit table index reaches.
const MAX_RECORDS: usize = 65_000;

struct Chunks<'a> {
    info: &'a [u8],
    smpl: &'a [u8],
    pdta: BTreeMap<[u8; 4], &'a [u8]>,
}

fn u16_at(data: &[u8], at: usize) -> Result<u16, Error> {
    data.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or(Error::Truncated)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, Error> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(Error::Truncated)
}

/// A chunk id, its payload and the data after it.
type Chunk<'a> = ([u8; 4], &'a [u8], &'a [u8]);

/// The next RIFF chunk: its id, its payload and the rest of `data`.
fn chunk(data: &[u8]) -> Result<Chunk<'_>, Error> {
    let id = data.get(..4).ok_or(Error::Truncated)?;
    let len = u32_at(data, 4)? as usize;
    let end = len.checked_add(8).ok_or(Error::Truncated)?;
    let body = data.get(8..end).ok_or(Error::Truncated)?;
    let rest = data.get(end + (len & 1)..).unwrap_or(&[]);
    Ok(([id[0], id[1], id[2], id[3]], body, rest))
}

fn parse(data: &[u8]) -> Result<Chunks<'_>, Error> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"sfbk" {
        return Err(Error::InvalidHeader);
    }
    let mut chunks = Chunks {
        info: &[],
        smpl: &[],
        pdta: BTreeMap::new(),
    };
    let mut rest = &data[12..];
    while rest.len() >= 8 {
        let (id, body, after) = chunk(rest)?;
        rest = after;
        if &id != b"LIST" || body.len() < 4 {
            continue;
        }
        let (kind, mut inner) = body.split_at(4);
        match kind {
            b"INFO" => chunks.info = body,
            b"sdta" | b"pdta" => {
                while inner.len() >= 8 {
                    let (id, body, after) = chunk(inner)?;
                    inner = after;
                    if kind == b"pdta" {
                        chunks.pdta.insert(id, body);
                    } else if &id == b"smpl" {
                        chunks.smpl = body;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(chunks)
}

impl<'a> Chunks<'a> {
    fn table(&self, id: &[u8; 4], record: usize) -> Result<&'a [u8], Error> {
        let table = *self.pdta.get(id).ok_or(Error::InvalidHeader)?;
        if table.len() < record || table.len() % record != 0 {
            return Err(Error::InvalidZone("preset table size"));
        }
        Ok(table)
    }
}

/// `(bank, program)` of every preset in the SoundFont.
pub(crate) fn available_presets(data: &[u8]) -> Result<BTreeSet<(u16, u16)>, Error> {
    let phdr = parse(data)?.table(b"phdr", PHDR)?;
    let records = phdr.len() / PHDR;
    (0..records.saturating_sub(1))
        .map(|i| Ok((u16_at(phdr, i * PHDR + 22)?, u16_at(phdr, i * PHDR + 20)?)))
        .collect()
}

/// Keys each `(bank, program)` has to sound, each with the velocities it is struck at.
pub(crate) type Wanted = BTreeMap<(u16, u16), BTreeMap<u8, BTreeSet<u8>>>;

/// Reject index columns that run backwards: walking them would take quadratic time.
fn ordered(table: &[u8], record: usize, field: usize) -> Result<(), Error> {
    let mut previous = 0;
    for at in (field..table.len()).step_by(record) {
        let value = u16_at(table, at)?;
        if value < previous {
            return Err(Error::InvalidZone("preset table order"));
        }
        previous = value;
    }
    Ok(())
}

/// A modulator: `destination += amount * source * amount source`.
#[derive(Clone, Copy)]
struct Modulator {
    source: u16,
    destination: u16,
    amount: i16,
    amount_source: u16,
    transform: u16,
}

impl Modulator {
    fn same_route(&self, other: &Self) -> bool {
        self.source == other.source
            && self.destination == other.destination
            && self.amount_source == other.amount_source
            && self.transform == other.transform
    }

    /// The offset for a note, or `None` when it follows a controller, which the
    /// synthesizer handles itself.
    fn value(&self, key: u8, velocity: u8) -> Option<f32> {
        Some(
            f32::from(self.amount)
                * source(self.source, key, velocity)?
                * source(self.amount_source, key, velocity)?,
        )
    }
}

/// The value of a modulator source for a note: 1 for no source, `None` for controllers.
fn source(code: u16, key: u8, velocity: u8) -> Option<f32> {
    if code & 0x80 != 0 {
        return None;
    }
    let value = match code & 0x7f {
        0 => return Some(1.0),
        2 => velocity,
        3 => key,
        _ => return None,
    };
    let mut x = f32::from(value) / 127.0;
    if code & 0x100 != 0 {
        x = 1.0 - x;
    }
    let concave = |x: f32| (-20.0 / 96.0 * ((1.0 - x) * (1.0 - x)).log10()).clamp(0.0, 1.0);
    let y = match code >> 10 {
        0 => x,
        1 => concave(x),
        2 => 1.0 - concave(1.0 - x),
        _ => f32::from(u8::from(x >= 0.5)),
    };
    Some(if code & 0x200 != 0 { 2.0 * y - 1.0 } else { y })
}

/// The generators and modulators of one zone.
#[derive(Clone, Default)]
struct Zone {
    generators: BTreeMap<u16, u16>,
    modulators: Vec<Modulator>,
}

impl Zone {
    /// Whether `value` lies in the range generator `id`; a zone without one takes all.
    fn covers(&self, id: u16, value: u8) -> bool {
        let (low, high) = self.range(id);
        (low..=high).contains(&value)
    }

    fn range(&self, id: u16) -> (u8, u8) {
        self.generators.get(&id).map_or((0, 127), |range| {
            let [low, high] = range.to_le_bytes();
            (low, high)
        })
    }
}

/// The tables of the preset or instrument level.
struct Level<'a> {
    bags: &'a [u8],
    generators: &'a [u8],
    modulators: &'a [u8],
}

impl Level<'_> {
    /// The zones `from..to` that end in `link`, with the global zone's settings merged in.
    fn zones(&self, from: usize, to: usize, link: u16) -> Result<Vec<Zone>, Error> {
        let mut global = Zone::default();
        let mut zones = Vec::new();
        for bag in from..to {
            let mut zone = global.clone();
            let generators = usize::from(u16_at(self.bags, bag * BAG)?)
                ..usize::from(u16_at(self.bags, (bag + 1) * BAG)?);
            for index in generators {
                let id = u16_at(self.generators, index * GEN)?;
                let value = u16_at(self.generators, index * GEN + 2)?;
                zone.generators.insert(id, value);
            }
            let modulators = usize::from(u16_at(self.bags, bag * BAG + 2)?)
                ..usize::from(u16_at(self.bags, (bag + 1) * BAG + 2)?);
            for index in modulators {
                let at = index * MOD;
                let modulator = Modulator {
                    source: u16_at(self.modulators, at)?,
                    destination: u16_at(self.modulators, at + 2)?,
                    amount: u16_at(self.modulators, at + 4)? as i16,
                    amount_source: u16_at(self.modulators, at + 6)?,
                    transform: u16_at(self.modulators, at + 8)?,
                };
                // A zone's modulator replaces the global one along the same route.
                zone.modulators.retain(|old| !old.same_route(&modulator));
                if zone.modulators.len() >= MAX_MODULATORS {
                    return Err(Error::InvalidZone("too many modulators"));
                }
                zone.modulators.push(modulator);
            }
            if zone.generators.contains_key(&link) {
                zones.push(zone);
            } else if bag == from {
                global = zone;
            }
        }
        Ok(zones)
    }
}

/// The value a generator has when no zone sets it.
fn default_value(id: u16) -> i32 {
    match id {
        8 => 13_500,
        21 | 23 | 25..=28 | 30 | 33..=36 | 38 => -12_000,
        56 => 100,
        _ => 0,
    }
}

/// Keep a generator inside the range the SF2 specification gives it. Modulators can push
/// values outside it, which makes the synthesizer's filter unstable.
fn limit(id: u16, value: i32) -> i32 {
    let (low, high) = match id {
        5..=7 | 10 | 11 => (-12_000, 12_000),
        8 => (1_500, 13_500),
        9 => (0, 960),
        13 => (-960, 960),
        15 | 16 | 29 => (0, 1_000),
        17 => (-500, 500),
        21 | 23 | 25 | 27 | 33 | 35 => (-12_000, 5_000),
        22 | 24 => (-16_000, 4_500),
        26 | 28 | 30 | 34 | 36 | 38 => (-12_000, 8_000),
        37 => (0, 1_440),
        // Negative values undo part of the synthesizer's own velocity curve.
        48 => (-1_440, 1_440),
        _ => (i32::from(i16::MIN), i32::from(i16::MAX)),
    };
    value.clamp(low, high)
}

/// The generators of one note through a preset zone and an instrument zone, modulators
/// applied: the key and velocity ranges are left to the caller.
fn flatten(preset: &Zone, instrument: &Zone, key: u8, velocity: u8) -> BTreeMap<u16, u16> {
    let mut values: BTreeMap<u16, i32> = instrument
        .generators
        .iter()
        .filter(|&(&id, _)| !matches!(id, KEY_RANGE | VEL_RANGE | SAMPLE_ID))
        .map(|(&id, &value)| (id, i32::from(value as i16)))
        .collect();
    let mut shift = |id: u16, by: i32| {
        if by != 0 && !INSTRUMENT_ONLY.contains(&id) {
            let value = values.entry(id).or_insert_with(|| default_value(id));
            *value = value.saturating_add(by);
        }
    };
    for (&id, &value) in &preset.generators {
        if !matches!(id, KEY_RANGE | VEL_RANGE | INSTRUMENT) {
            shift(id, i32::from(value as i16));
        }
    }
    let mut modulation = BTreeMap::<u16, f32>::new();
    for modulator in instrument.modulators.iter().chain(&preset.modulators) {
        if let Some(value) = modulator.value(key, velocity) {
            *modulation.entry(modulator.destination).or_default() += value;
        }
    }
    // The synthesizer always applies the default velocity curve; bake only the difference
    // from what this zone asks for. Without an instrument modulator on that route the
    // default is still in force beneath the preset's.
    let default = Modulator {
        source: DEFAULT_VELOCITY_SOURCE,
        destination: INITIAL_ATTENUATION,
        amount: DEFAULT_VELOCITY_ATTENUATION as i16,
        amount_source: 0,
        transform: 0,
    };
    if instrument
        .modulators
        .iter()
        .any(|modulator| modulator.same_route(&default))
    {
        let applied = default.value(key, velocity).unwrap_or(0.0);
        *modulation.entry(INITIAL_ATTENUATION).or_default() -= applied;
    }
    for (id, value) in modulation {
        let scale = if id == INITIAL_ATTENUATION {
            1.0 / ATTENUATION_SCALE
        } else {
            1.0
        };
        shift(id, (value * scale).round() as i32);
    }
    values
        .into_iter()
        .map(|(id, value)| {
            let value = limit(id, value) as i16;
            (id, value as u16)
        })
        .collect()
}

/// A zone of the rebuilt SoundFont.
struct FlatZone {
    keys: (u8, u8),
    velocities: (u8, u8),
    sample: usize,
    generators: BTreeMap<u16, u16>,
}

/// Split the velocities into bands, one around each velocity in `struck`.
fn bands(struck: &BTreeSet<u8>) -> Vec<(u8, u8, u8)> {
    let struck: Vec<u8> = struck.iter().copied().collect();
    struck
        .iter()
        .enumerate()
        .map(|(i, &velocity)| {
            let low = i
                .checked_sub(1)
                .map_or(0, |i| struck[i].midpoint(velocity) + 1);
            let high = struck
                .get(i + 1)
                .map_or(127, |&next| velocity.midpoint(next));
            (low, high, velocity)
        })
        .collect()
}

/// The zones that sound the wanted notes of each preset found, by `phdr` index.
/// Velocities are grouped `step` apart.
fn zones(chunks: &Chunks<'_>, wanted: &Wanted, step: u8) -> Result<Vec<Preset>, Error> {
    let phdr = chunks.table(b"phdr", PHDR)?;
    let inst = chunks.table(b"inst", INST)?;
    let preset_level = Level {
        bags: chunks.table(b"pbag", BAG)?,
        generators: chunks.table(b"pgen", GEN)?,
        modulators: chunks.pdta.get(b"pmod").copied().unwrap_or(&[]),
    };
    let instrument_level = Level {
        bags: chunks.table(b"ibag", BAG)?,
        generators: chunks.table(b"igen", GEN)?,
        modulators: chunks.pdta.get(b"imod").copied().unwrap_or(&[]),
    };
    ordered(phdr, PHDR, 24)?;
    ordered(inst, INST, 20)?;
    for level in [&preset_level, &instrument_level] {
        ordered(level.bags, BAG, 0)?;
        ordered(level.bags, BAG, 2)?;
    }
    let mut instruments = BTreeMap::<usize, Vec<Zone>>::new();
    let mut found = Vec::new();
    let mut total = 0;
    for preset in 0..(phdr.len() / PHDR).saturating_sub(1) {
        let at = preset * PHDR;
        let Some(keys) = wanted.get(&(u16_at(phdr, at + 22)?, u16_at(phdr, at + 20)?)) else {
            continue;
        };
        let from = usize::from(u16_at(phdr, at + 24)?);
        let to = usize::from(u16_at(phdr, at + PHDR + 24)?);
        let preset_zones = preset_level.zones(from, to, INSTRUMENT)?;
        let mut flat = Vec::new();
        for (&key, struck) in keys {
            let grouped: BTreeSet<u8> = struck
                .iter()
                .map(|velocity| (velocity / step * step + step / 2).min(127))
                .collect();
            let struck = if step > 1 { &grouped } else { struck };
            for (low, high, velocity) in bands(struck) {
                for preset_zone in &preset_zones {
                    if !preset_zone.covers(KEY_RANGE, key)
                        || !preset_zone.covers(VEL_RANGE, velocity)
                    {
                        continue;
                    }
                    let id = usize::from(preset_zone.generators[&INSTRUMENT]);
                    if let std::collections::btree_map::Entry::Vacant(entry) = instruments.entry(id)
                    {
                        let from = usize::from(u16_at(inst, id * INST + 20)?);
                        let to = usize::from(u16_at(inst, (id + 1) * INST + 20)?);
                        entry.insert(instrument_level.zones(from, to, SAMPLE_ID)?);
                    }
                    for zone in &instruments[&id] {
                        if !zone.covers(KEY_RANGE, key) || !zone.covers(VEL_RANGE, velocity) {
                            continue;
                        }
                        // The band, cut to what both zones answer to.
                        let (zone_low, zone_high) = zone.range(VEL_RANGE);
                        let (preset_low, preset_high) = preset_zone.range(VEL_RANGE);
                        total += 1;
                        if total > MAX_RECORDS {
                            return Err(Error::TooManyZones(total));
                        }
                        flat.push(FlatZone {
                            keys: (key, key),
                            velocities: (
                                low.max(zone_low).max(preset_low),
                                high.min(zone_high).min(preset_high),
                            ),
                            sample: usize::from(zone.generators[&SAMPLE_ID]),
                            generators: flatten(preset_zone, zone, key, velocity),
                        });
                    }
                }
            }
        }
        found.push(Preset {
            header: phdr[at..at + PHDR].to_vec(),
            zones: flat,
        });
    }
    Ok(found)
}

/// A preset of the rebuilt SoundFont: its `phdr` record and zones.
struct Preset {
    header: Vec<u8>,
    zones: Vec<FlatZone>,
}

/// The preset of each free-reed patch, its samples numbered from `first_sample`.
fn reed_presets(patches: &Patches, first_sample: usize) -> (Vec<Preset>, Vec<reeds::Source>) {
    let mut sources = Vec::new();
    let mut numbers = BTreeMap::new();
    let presets = patches
        .iter()
        .map(|(program, patch, keys)| {
            let mut header = vec![0; PHDR];
            header[..11].copy_from_slice(b"acorde reed");
            header[20..22].copy_from_slice(&u16::from(*program).to_le_bytes());
            let zones = keys
                .iter()
                .flat_map(|&key| reeds::zones(*patch, key).into_iter().map(move |z| (key, z)))
                .map(|(key, zone)| {
                    let sample = *numbers.entry(zone.source).or_insert_with(|| {
                        sources.push(zone.source);
                        first_sample + sources.len() - 1
                    });
                    FlatZone {
                        keys: (key, key),
                        velocities: zone.velocities,
                        sample,
                        generators: zone.generators,
                    }
                })
                .collect();
            Preset { header, zones }
        })
        .collect();
    (presets, sources)
}

/// The `pdta` tables naming each found preset after one instrument of its flat zones.
struct Tables {
    phdr: Vec<u8>,
    pbag: Vec<u8>,
    pgen: Vec<u8>,
    inst: Vec<u8>,
    ibag: Vec<u8>,
    igen: Vec<u8>,
}

fn record(table: &mut Vec<u8>, fields: &[u16]) {
    for field in fields {
        table.extend_from_slice(&field.to_le_bytes());
    }
}

/// `index` maps the original sample numbers to the rebuilt ones.
fn tables(presets: &[Preset], index: &BTreeMap<usize, u16>, factor: i32) -> Result<Tables, Error> {
    let mut out = Tables {
        phdr: Vec::new(),
        pbag: Vec::new(),
        pgen: Vec::new(),
        inst: Vec::new(),
        ibag: Vec::new(),
        igen: Vec::new(),
    };
    let short = |value: usize| u16::try_from(value).map_err(|_| Error::TooManyZones(value));
    for (number, Preset { header, zones }) in presets.iter().enumerate() {
        let original = header.as_slice();
        out.phdr.extend_from_slice(&original[..24]);
        record(&mut out.phdr, &[short(number)?]);
        out.phdr.extend_from_slice(&original[26..]);
        record(&mut out.pbag, &[short(number)?, 0]);
        record(&mut out.pgen, &[INSTRUMENT, short(number)?]);
        out.inst.extend_from_slice(&original[..20]);
        record(&mut out.inst, &[short(out.ibag.len() / BAG)?]);
        for zone in zones {
            record(&mut out.ibag, &[short(out.igen.len() / GEN)?, 0]);
            record(
                &mut out.igen,
                &[KEY_RANGE, u16::from_le_bytes(zone.keys.into())],
            );
            record(
                &mut out.igen,
                &[VEL_RANGE, u16::from_le_bytes(zone.velocities.into())],
            );
            for (&id, &value) in &zone.generators {
                let value = if ADDRESS_OFFSETS.contains(&id) {
                    (i32::from(value as i16) * factor)
                        .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
                        as u16
                } else {
                    value
                };
                record(&mut out.igen, &[id, value]);
            }
            let sample = *index.get(&zone.sample).ok_or(Error::InvalidSample)?;
            record(&mut out.igen, &[SAMPLE_ID, sample]);
        }
    }
    // Terminal records.
    let count = short(presets.len())?;
    let mut end = [0_u8; PHDR];
    end[24..26].copy_from_slice(&count.to_le_bytes());
    out.phdr.extend_from_slice(&end);
    record(&mut out.pbag, &[count, 0]);
    record(&mut out.pgen, &[0, 0]);
    out.inst.extend_from_slice(&[0; 20]);
    record(&mut out.inst, &[short(out.ibag.len() / BAG)?]);
    record(&mut out.ibag, &[short(out.igen.len() / GEN)?, 0]);
    record(&mut out.igen, &[0, 0]);
    if out.igen.len() / GEN > MAX_RECORDS {
        return Err(Error::TooManyZones(out.igen.len() / GEN));
    }
    Ok(out)
}

/// One decoded sample with its loop, in frames from its start.
struct Sample {
    pcm: Vec<i16>,
    loop_start: usize,
    loop_end: usize,
}

fn decode(chunks: &Chunks<'_>, shdr: &[u8], at: usize) -> Result<Sample, Error> {
    let start = u32_at(shdr, at + 20)? as usize;
    let end = u32_at(shdr, at + 24)? as usize;
    let loop_start = u32_at(shdr, at + 28)? as usize;
    let loop_end = u32_at(shdr, at + 32)? as usize;
    if u16_at(shdr, at + 44)? & COMPRESSED != 0 {
        // SF3: byte range of an Ogg stream; the loop counts from the sample start.
        let stream = chunks.smpl.get(start..end).ok_or(Error::InvalidSample)?;
        let pcm = decode_vorbis(stream)?;
        let loop_end = loop_end.min(pcm.len());
        Ok(Sample {
            loop_start: loop_start.min(loop_end),
            loop_end,
            pcm,
        })
    } else {
        let bytes = start
            .checked_mul(2)
            .zip(end.checked_mul(2))
            .and_then(|(a, b)| chunks.smpl.get(a..b))
            .ok_or(Error::InvalidSample)?;
        if bytes.len() / 2 > MAX_DECODED_FRAMES {
            return Err(Error::SampleTooLarge(bytes.len() / 2));
        }
        let pcm: Vec<i16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        let loop_end = loop_end.saturating_sub(start).min(pcm.len());
        Ok(Sample {
            loop_start: loop_start.saturating_sub(start).min(loop_end),
            loop_end,
            pcm,
        })
    }
}

#[cfg(feature = "sf3-vorbis")]
pub(crate) fn decode_vorbis(stream: &[u8]) -> Result<Vec<i16>, Error> {
    let error = |_| Error::Decode("invalid SF3 Vorbis stream".to_string());
    let mut reader =
        lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(stream)).map_err(error)?;
    if reader.ident_hdr.audio_channels != 1 {
        return Err(Error::InvalidSample);
    }
    let mut pcm = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().map_err(error)? {
        pcm.extend(packet);
        if pcm.len() > MAX_DECODED_FRAMES {
            return Err(Error::SampleTooLarge(pcm.len()));
        }
    }
    Ok(pcm)
}

#[cfg(not(feature = "sf3-vorbis"))]
pub(crate) fn decode_vorbis(_stream: &[u8]) -> Result<Vec<i16>, Error> {
    Err(Error::UnsupportedCompression(
        crate::SampleCompression::Vorbis,
    ))
}

/// Taps on each side of an interpolated point.
const TAPS: usize = 16;

/// Blackman-windowed sinc at the half-sample offsets `0.5, 1.5, …`, normalized to unity gain.
fn kernel() -> [f32; TAPS] {
    let mut taps = [0.0_f32; TAPS];
    let width = TAPS as f64;
    for (i, tap) in taps.iter_mut().enumerate() {
        let x = i as f64 + 0.5;
        let sinc = (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x);
        let phase = std::f64::consts::PI * x / width;
        let window = 0.42 + 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
        *tap = (sinc * window) as f32;
    }
    let sum: f32 = taps.iter().sum::<f32>() * 2.0;
    taps.map(|tap| tap / sum)
}

/// Double the sample rate. Original frames are kept; the points between them are
/// interpolated, reading around the loop as playback will.
fn oversample(sample: &Sample) -> Sample {
    let taps = kernel();
    let length = sample.pcm.len();
    let loop_length = sample.loop_end - sample.loop_start;
    let read = |index: usize, centre: usize| -> f32 {
        let index = if loop_length >= 2 && centre < sample.loop_end && index >= sample.loop_end {
            sample.loop_start + (index - sample.loop_end) % loop_length
        } else {
            index
        };
        sample.pcm.get(index).copied().map_or(0.0, f32::from)
    };
    let wide: Vec<f32> = sample.pcm.iter().copied().map(f32::from).collect();
    let mut pcm = Vec::with_capacity(length * 2);
    for (centre, &original) in sample.pcm.iter().enumerate() {
        pcm.push(original);
        let end = if loop_length >= 2 && centre < sample.loop_end {
            sample.loop_end
        } else {
            length
        };
        let mut between = 0.0_f32;
        if centre + 1 >= TAPS && centre + TAPS < end {
            // Away from both ends and the loop point every tap reads the sample itself.
            let window: &[f32; 2 * TAPS] = wide[centre + 1 - TAPS..]
                .first_chunk()
                .expect("window inside the sample");
            for (i, tap) in taps.iter().enumerate() {
                between += tap * (window[TAPS - 1 - i] + window[TAPS + i]);
            }
        } else {
            for (i, tap) in taps.iter().enumerate() {
                let before = centre
                    .checked_sub(i)
                    .map_or(0.0, |index| read(index, centre));
                between += tap * (before + read(centre + 1 + i, centre));
            }
        }
        pcm.push(between.round().clamp(-32768.0, 32767.0) as i16);
    }
    Sample {
        pcm,
        loop_start: sample.loop_start * 2,
        loop_end: sample.loop_end * 2,
    }
}

fn push_chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    if !body.len().is_multiple_of(2) {
        out.push(0);
    }
}

/// An SF2 holding what the `wanted` notes use: samples decoded and, with `high_quality`,
/// oversampled, and every zone flattened with the SoundFont's note-on modulators applied.
pub(crate) fn prepare(
    data: &[u8],
    wanted: &Wanted,
    high_quality: bool,
    patches: &Patches,
) -> Result<Vec<u8>, Error> {
    let chunks = parse(data)?;
    let mut fallback = Wanted::new();
    let wanted = if wanted.is_empty() {
        let first = *available_presets(data)?.first().ok_or(Error::NoPresets)?;
        fallback.insert(first, BTreeMap::from([(60, BTreeSet::from([64]))]));
        &fallback
    } else {
        wanted
    };
    // A large score may not fit the 16-bit tables with every velocity kept apart.
    let mut step = 1;
    let mut presets = loop {
        match zones(&chunks, wanted, step) {
            Err(Error::TooManyZones(_)) if step < 64 => step *= 8,
            found => break found?,
        }
    };
    let factor = if high_quality { 2 } else { 1 };
    let shdr = chunks.table(b"shdr", SHDR)?;
    let used: BTreeSet<usize> = presets
        .iter()
        .flat_map(|preset| preset.zones.iter().map(|zone| zone.sample))
        .collect();
    let mut index = BTreeMap::new();
    let mut headers = Vec::new();
    let mut smpl = Vec::new();
    for &sample_id in &used {
        let at = sample_id * SHDR;
        if at + 2 * SHDR > shdr.len() {
            return Err(Error::InvalidSample);
        }
        let mut header = shdr[at..at + SHDR].to_vec();
        let mut sample = decode(&chunks, shdr, at)?;
        if high_quality {
            sample = oversample(&sample);
            let rate = u32_at(shdr, at + 36)?.saturating_mul(2);
            header[36..40].copy_from_slice(&rate.to_le_bytes());
        }
        let start = smpl.len() / 2;
        if start + sample.pcm.len() + GUARD > MAX_PREPARED_FRAMES {
            return Err(Error::SampleTooLarge(start + sample.pcm.len()));
        }
        smpl.extend(sample.pcm.iter().flat_map(|value| value.to_le_bytes()));
        smpl.resize(smpl.len() + GUARD * 2, 0);
        for (offset, value) in [
            (20, start),
            (24, start + sample.pcm.len().max(1)),
            (28, start + sample.loop_start),
            (32, start + sample.loop_end),
        ] {
            header[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
        }
        let kind = u16_at(shdr, at + 44)? & !COMPRESSED;
        header[44..46].copy_from_slice(&kind.to_le_bytes());
        index.insert(
            sample_id,
            u16::try_from(index.len()).map_err(|_| Error::InvalidSample)?,
        );
        headers.extend_from_slice(&header);
    }
    let first_reed = shdr.len() / SHDR;
    let (reed_presets, reed_samples) = reed_presets(patches, first_reed);
    presets.extend(reed_presets);
    for (number, &source) in reed_samples.iter().enumerate() {
        let reed = reeds::sample(source, high_quality)?;
        let mut sample = Sample {
            pcm: reed.pcm,
            loop_start: reed.loop_start,
            loop_end: reed.loop_end,
        };
        let mut rate = reed.rate;
        // Synthesized loops are already made at twice the rate.
        if high_quality && !matches!(source, reeds::Source::Synthesized { .. }) {
            sample = oversample(&sample);
            rate = rate.saturating_mul(2);
        }
        let start = smpl.len() / 2;
        if start + sample.pcm.len() + GUARD > MAX_PREPARED_FRAMES {
            return Err(Error::SampleTooLarge(start + sample.pcm.len()));
        }
        smpl.extend(sample.pcm.iter().flat_map(|value| value.to_le_bytes()));
        smpl.resize(smpl.len() + GUARD * 2, 0);
        let mut header = [0_u8; SHDR];
        header[..11].copy_from_slice(b"acorde reed");
        for (offset, value) in [
            (20, start),
            (24, start + sample.pcm.len()),
            (28, start + sample.loop_start),
            (32, start + sample.loop_end),
        ] {
            header[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
        }
        header[36..40].copy_from_slice(&rate.to_le_bytes());
        header[40] = reed.root;
        header[44] = 1;
        index.insert(
            first_reed + number,
            u16::try_from(index.len()).map_err(|_| Error::InvalidSample)?,
        );
        headers.extend_from_slice(&header);
    }
    headers.extend_from_slice(&[0; SHDR]);
    let tables = tables(&presets, &index, factor)?;

    let mut sdta = b"sdta".to_vec();
    push_chunk(&mut sdta, b"smpl", &smpl);
    let mut pdta = b"pdta".to_vec();
    for (id, body) in [
        (b"phdr", &tables.phdr),
        (b"pbag", &tables.pbag),
        (b"pmod", &vec![0; MOD]),
        (b"pgen", &tables.pgen),
        (b"inst", &tables.inst),
        (b"ibag", &tables.ibag),
        (b"imod", &vec![0; MOD]),
        (b"igen", &tables.igen),
        (b"shdr", &headers),
    ] {
        push_chunk(&mut pdta, id, body);
    }
    let mut body = b"sfbk".to_vec();
    push_chunk(&mut body, b"LIST", chunks.info);
    push_chunk(&mut body, b"LIST", &sdta);
    push_chunk(&mut body, b"LIST", &pdta);
    let mut out = Vec::with_capacity(body.len() + 8);
    push_chunk(&mut out, b"RIFF", &body);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversampling_keeps_frames_and_interpolates_a_sine() {
        let pcm: Vec<i16> = (0..400)
            .map(|i| (10_000.0 * (i as f64 * 0.3).sin()) as i16)
            .collect();
        let out = oversample(&Sample {
            pcm: pcm.clone(),
            loop_start: 0,
            loop_end: 0,
        });
        assert_eq!(out.pcm.len(), 800);
        for i in 40..360 {
            assert_eq!(out.pcm[2 * i], pcm[i]);
            let exact = 10_000.0 * ((i as f64 + 0.5) * 0.3).sin();
            assert!((f64::from(out.pcm[2 * i + 1]) - exact).abs() < 20.0);
        }
    }

    #[test]
    fn oversampling_reads_around_the_loop() {
        // A loop of exactly one period: the point before its end must see the loop start.
        let period = 20;
        let pcm: Vec<i16> = (0..60)
            .map(|i| (10_000.0 * (std::f64::consts::TAU * i as f64 / period as f64).sin()) as i16)
            .collect();
        let out = oversample(&Sample {
            pcm: pcm[..40].to_vec(),
            loop_start: 20,
            loop_end: 40,
        });
        let exact = 10_000.0 * (std::f64::consts::TAU * 39.5 / period as f64).sin();
        assert!((f64::from(out.pcm[79]) - exact).abs() < 50.0);
        assert_eq!((out.loop_start, out.loop_end), (40, 80));
    }

    #[test]
    fn malformed_tables_are_errors() {
        assert!(prepare(b"RIFF\0\0\0\0sfbk", &Wanted::new(), true, &Patches::new()).is_err());
        assert!(available_presets(b"nope").is_err());
    }

    #[test]
    fn modulator_sources_follow_the_sf2_curves() {
        // Falling concave velocity: silent at 0, nothing at full velocity.
        assert_eq!(source(0x0502, 60, 127), Some(0.0));
        assert_eq!(source(0x0502, 60, 0), Some(1.0));
        let half = source(0x0502, 60, 64).unwrap();
        assert!((half - 0.124).abs() < 0.002, "{half}");
        // Linear velocity, bipolar key, no source, and a controller.
        assert_eq!(source(0x0002, 0, 127), Some(1.0));
        assert_eq!(source(0x0203, 0, 0), Some(-1.0));
        assert_eq!(source(0, 1, 1), Some(1.0));
        assert_eq!(source(0x0081, 1, 1), None);
    }

    #[test]
    fn a_velocity_modulator_opens_the_filter() {
        let mut preset = Zone::default();
        preset.modulators.push(Modulator {
            source: 0x0002,
            destination: 8,
            amount: 6_000,
            amount_source: 0,
            transform: 0,
        });
        let mut instrument = Zone::default();
        instrument.generators.insert(8, 6_000);
        let soft = flatten(&preset, &instrument, 60, 32);
        let loud = flatten(&preset, &instrument, 60, 127);
        assert_eq!(loud[&8], 12_000);
        assert!(soft[&8] > 6_000 && soft[&8] < loud[&8]);
    }

    #[test]
    fn velocity_bands_cover_every_velocity_once() {
        assert_eq!(
            bands(&BTreeSet::from([40, 80])),
            [(0, 60, 40), (61, 127, 80)]
        );
    }
}
