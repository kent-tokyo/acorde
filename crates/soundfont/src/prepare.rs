//! Rebuild a SoundFont for the full synthesizer: keep only the samples the requested
//! presets use, decode SF3 (Ogg/Vorbis) streams, and optionally oversample them by two.
//!
//! The synthesizer interpolates linearly, which dulls high notes and adds aliasing.
//! Playing windowed-sinc oversampled data moves those errors far above the audible band
//! without any cost at render time.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Error, MAX_DECODED_FRAMES};

/// Total decoded frames (after oversampling) a rebuilt SoundFont may hold: 256 MiB of PCM16.
pub(crate) const MAX_PREPARED_FRAMES: usize = 128 * 1024 * 1024;

const PHDR: usize = 38;
const BAG: usize = 4;
const GEN: usize = 4;
const INST: usize = 22;
const SHDR: usize = 46;
/// Zero frames the SF2 format requires after every sample.
const GUARD: usize = 46;
/// Silent data every dropped sample points at, wide enough that a zone's address offsets
/// stay inside it.
const SILENCE: usize = 131_072;
const SILENT_REGION: (usize, usize) = (40_000, 90_000);
/// Generator ids.
const INSTRUMENT: u16 = 41;
const KEY_RANGE: u16 = 43;
const SAMPLE_ID: u16 = 53;
const ADDRESS_OFFSETS: [u16; 8] = [0, 1, 2, 3, 4, 12, 45, 50];
/// Flag in the sample type of an SF3 compressed sample.
const COMPRESSED: u16 = 0x10;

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

/// The values of generator `wanted` in the zones `from..to` of a bag table that answer
/// to one of `keys`, each with the keys that reach it.
fn zone_links(
    bags: &[u8],
    generators: &[u8],
    from: usize,
    to: usize,
    wanted: u16,
    keys: &BTreeSet<u8>,
    mut visit: impl FnMut(u16, &BTreeSet<u8>),
) -> Result<(), Error> {
    // A first zone without the link is global: its key range applies to the others.
    let mut default_range = (0, 127);
    for bag in from..to {
        let start = usize::from(u16_at(bags, bag * BAG)?);
        let end = usize::from(u16_at(bags, (bag + 1) * BAG)?);
        let mut range = default_range;
        let mut link = None;
        for index in start..end {
            let id = u16_at(generators, index * GEN)?;
            let value = u16_at(generators, index * GEN + 2)?;
            if id == KEY_RANGE {
                let [low, high] = value.to_le_bytes();
                range = (low, high);
            } else if id == wanted {
                link = Some(value);
            }
        }
        match link {
            Some(link) => {
                let reached: BTreeSet<u8> = keys
                    .iter()
                    .copied()
                    .filter(|key| (range.0..=range.1).contains(key))
                    .collect();
                if !reached.is_empty() {
                    visit(link, &reached);
                }
            }
            None if bag == from => default_range = range,
            None => {}
        }
    }
    Ok(())
}

/// Whether the zones `from..to` start with a global zone that moves sample addresses.
fn global_offsets(bags: &[u8], generators: &[u8], from: usize, to: usize) -> Result<bool, Error> {
    if from >= to {
        return Ok(false);
    }
    let start = usize::from(u16_at(bags, from * BAG)?);
    let end = usize::from(u16_at(bags, (from + 1) * BAG)?);
    let mut offsets = false;
    for index in start..end {
        let id = u16_at(generators, index * GEN)?;
        if id == SAMPLE_ID {
            return Ok(false);
        }
        offsets |= ADDRESS_OFFSETS.contains(&id) && u16_at(generators, index * GEN + 2)? != 0;
    }
    Ok(offsets)
}

/// Keys each `(bank, program)` has to sound.
pub(crate) type Wanted = BTreeMap<(u16, u16), BTreeSet<u8>>;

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

/// Instruments and samples the notes in `wanted` reach.
fn used(chunks: &Chunks<'_>, wanted: &Wanted) -> Result<(BTreeSet<usize>, BTreeSet<usize>), Error> {
    let phdr = chunks.table(b"phdr", PHDR)?;
    let pbag = chunks.table(b"pbag", BAG)?;
    let pgen = chunks.table(b"pgen", GEN)?;
    let inst = chunks.table(b"inst", INST)?;
    let ibag = chunks.table(b"ibag", BAG)?;
    let igen = chunks.table(b"igen", GEN)?;
    ordered(phdr, PHDR, 24)?;
    ordered(pbag, BAG, 0)?;
    ordered(inst, INST, 20)?;
    ordered(ibag, BAG, 0)?;
    let mut instruments = BTreeMap::<usize, BTreeSet<u8>>::new();
    for preset in 0..(phdr.len() / PHDR).saturating_sub(1) {
        let at = preset * PHDR;
        let Some(keys) = wanted.get(&(u16_at(phdr, at + 22)?, u16_at(phdr, at + 20)?)) else {
            continue;
        };
        let from = usize::from(u16_at(phdr, at + 24)?);
        let to = usize::from(u16_at(phdr, at + PHDR + 24)?);
        zone_links(pbag, pgen, from, to, INSTRUMENT, keys, |id, reached| {
            instruments
                .entry(usize::from(id))
                .or_default()
                .extend(reached);
        })?;
    }
    let mut samples = BTreeSet::new();
    for (&instrument, keys) in &instruments {
        let from = usize::from(u16_at(inst, instrument * INST + 20)?);
        let to = usize::from(u16_at(inst, (instrument + 1) * INST + 20)?);
        // Address offsets in a global zone move every zone of the instrument, so none of
        // its samples can be swapped for silence.
        let all: BTreeSet<u8> = (0..128).collect();
        let keys = if global_offsets(ibag, igen, from, to)? {
            &all
        } else {
            keys
        };
        zone_links(ibag, igen, from, to, SAMPLE_ID, keys, |id, _| {
            samples.insert(usize::from(id));
        })?;
    }
    Ok((instruments.into_keys().collect(), samples))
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
fn decode_vorbis(stream: &[u8]) -> Result<Vec<i16>, Error> {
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
fn decode_vorbis(_stream: &[u8]) -> Result<Vec<i16>, Error> {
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
    let mut pcm = Vec::with_capacity(length * 2);
    for (centre, &original) in sample.pcm.iter().enumerate() {
        pcm.push(original);
        let mut between = 0.0_f32;
        for (i, tap) in taps.iter().enumerate() {
            let before = centre
                .checked_sub(i)
                .map_or(0.0, |index| read(index, centre));
            between += tap * (before + read(centre + 1 + i, centre));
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

/// Rewrite the instrument generators for the rebuilt sample data: address offsets of
/// zones playing a kept sample scale with its sample rate, and those of dropped ones clear.
fn rewrite_offsets(
    chunks: &Chunks<'_>,
    instruments: &BTreeSet<usize>,
    samples: &BTreeSet<usize>,
    factor: i32,
) -> Result<Vec<u8>, Error> {
    let inst = chunks.table(b"inst", INST)?;
    let ibag = chunks.table(b"ibag", BAG)?;
    let mut igen = chunks.table(b"igen", GEN)?.to_vec();
    for instrument in 0..(inst.len() / INST).saturating_sub(1) {
        let from = usize::from(u16_at(inst, instrument * INST + 20)?);
        let to = usize::from(u16_at(inst, (instrument + 1) * INST + 20)?);
        for bag in from..to {
            let start = usize::from(u16_at(ibag, bag * BAG)?);
            let end = usize::from(u16_at(ibag, (bag + 1) * BAG)?);
            let mut sample = None;
            for index in start..end {
                if u16_at(&igen, index * GEN)? == SAMPLE_ID {
                    sample = Some(usize::from(u16_at(&igen, index * GEN + 2)?));
                }
            }
            // A global zone has no sample and serves every zone of its instrument.
            let kept = sample.map_or_else(
                || instruments.contains(&instrument),
                |sample| samples.contains(&sample),
            );
            let scale = if kept { factor } else { 0 };
            for index in start..end {
                let at = index * GEN;
                if !ADDRESS_OFFSETS.contains(&u16_at(&igen, at)?) {
                    continue;
                }
                let value = i32::from(u16_at(&igen, at + 2)? as i16);
                let value = (value * scale).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                igen[at + 2..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    Ok(igen)
}

/// An SF2 holding the samples the `wanted` notes use, decoded and, with `high_quality`,
/// oversampled. Everything else stays listed but plays silence.
pub(crate) fn prepare(data: &[u8], wanted: &Wanted, high_quality: bool) -> Result<Vec<u8>, Error> {
    let chunks = parse(data)?;
    let (instruments, samples) = used(&chunks, wanted)?;
    let factor = if high_quality { 2 } else { 1 };
    let mut shdr = chunks.table(b"shdr", SHDR)?.to_vec();
    let count = shdr.len() / SHDR - 1;
    let mut smpl = vec![0_u8; SILENCE * 2];
    for index in 0..count {
        let at = index * SHDR;
        let (start, end, loop_start, loop_end) = if samples.contains(&index) {
            let mut sample = decode(&chunks, &shdr, at)?;
            if high_quality {
                sample = oversample(&sample);
                let rate = u32_at(&shdr, at + 36)?.saturating_mul(2);
                shdr[at + 36..at + 40].copy_from_slice(&rate.to_le_bytes());
            }
            let start = smpl.len() / 2;
            if start + sample.pcm.len() + GUARD > MAX_PREPARED_FRAMES {
                return Err(Error::SampleTooLarge(start + sample.pcm.len()));
            }
            smpl.extend(sample.pcm.iter().flat_map(|value| value.to_le_bytes()));
            smpl.resize(smpl.len() + GUARD * 2, 0);
            (
                start,
                start + sample.pcm.len().max(1),
                start + sample.loop_start,
                start + sample.loop_end,
            )
        } else {
            let (from, to) = SILENT_REGION;
            (from, to, from, to)
        };
        for (offset, value) in [(20, start), (24, end), (28, loop_start), (32, loop_end)] {
            shdr[at + offset..at + offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
        }
        let kind = u16_at(&shdr, at + 44)? & !COMPRESSED;
        shdr[at + 44..at + 46].copy_from_slice(&kind.to_le_bytes());
    }
    let igen = rewrite_offsets(&chunks, &instruments, &samples, factor)?;

    let mut sdta = b"sdta".to_vec();
    push_chunk(&mut sdta, b"smpl", &smpl);
    let mut pdta = b"pdta".to_vec();
    for id in [
        b"phdr", b"pbag", b"pmod", b"pgen", b"inst", b"ibag", b"imod", b"igen", b"shdr",
    ] {
        let body: &[u8] = match id {
            b"igen" => &igen,
            b"shdr" => &shdr,
            _ => chunks.pdta.get(id).copied().ok_or(Error::InvalidHeader)?,
        };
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
        assert!(prepare(b"RIFF\0\0\0\0sfbk", &Wanted::new(), true).is_err());
        assert!(available_presets(b"nope").is_err());
    }
}
