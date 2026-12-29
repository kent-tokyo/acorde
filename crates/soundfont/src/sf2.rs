//! SF2 `pdta` tables and the zones materialized from them.
use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct SfPresetHeader {
    pub(super) bank: u16,
    pub(super) program: u16,
    pub(super) bag_index: usize,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SfInstrumentHeader {
    pub(super) bag_index: usize,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SfBag {
    pub(super) generator_index: usize,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SfGenerator {
    pub(super) operator: u16,
    pub(super) amount: i16,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SfSampleHeader {
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) start_loop: u32,
    pub(super) end_loop: u32,
    pub(super) sample_rate: u32,
    pub(super) root_key: u8,
    pub(super) sample_link: u16,
    pub(super) sample_type: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SampleLayoutError {
    UnsupportedType {
        sample_type: u16,
    },
    InvalidLink {
        linked_sample_id: u64,
        reason: &'static str,
    },
}

pub(super) fn sample_channel_layout(
    samples: &[SfSampleHeader],
    sample_index: usize,
    format: SoundFontFormat,
) -> Result<SampleChannelLayout, SampleLayoutError> {
    let sample = samples
        .get(sample_index)
        .ok_or(SampleLayoutError::InvalidLink {
            linked_sample_id: sample_index as u64,
            reason: "sample index",
        })?;
    let sample_type = match (format, sample.sample_type) {
        // SF3 marks compressed variants with bit 0x10 while retaining the
        // SF2 mono/right/left low bits.
        (SoundFontFormat::Sf3, 0x11) => 1,
        (SoundFontFormat::Sf3, 0x12) => 2,
        (SoundFontFormat::Sf3, 0x14) => 4,
        _ => sample.sample_type,
    };
    match sample_type {
        1 => Ok(SampleChannelLayout::Mono),
        2 | 4 => {
            // FluidR3Mono and similar SF3 assets retain the compressed
            // left/right marker while storing a standalone mono Ogg stream
            // with a zero link.  It is not a stereo pair; expose its actual
            // one-channel decode contract instead of inventing a partner.
            if format == SoundFontFormat::Sf3 && sample.sample_link == 0 {
                return Ok(SampleChannelLayout::Mono);
            }
            let linked_index = usize::from(sample.sample_link);
            let Some(linked) = samples.get(linked_index) else {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample index",
                });
            };
            let expected_type = if sample_type == 2 { 4 } else { 2 };
            let linked_type = match (format, linked.sample_type) {
                (SoundFontFormat::Sf3, 0x11) => 1,
                (SoundFontFormat::Sf3, 0x12) => 2,
                (SoundFontFormat::Sf3, 0x14) => 4,
                _ => linked.sample_type,
            };
            if linked_type != expected_type {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample type",
                });
            }
            if usize::from(linked.sample_link) != sample_index {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample back-reference",
                });
            }
            if sample.sample_rate != linked.sample_rate
                || sample.end.saturating_sub(sample.start)
                    != linked.end.saturating_sub(linked.start)
                || sample.start_loop.saturating_sub(sample.start)
                    != linked.start_loop.saturating_sub(linked.start)
                || sample.end_loop.saturating_sub(sample.start)
                    != linked.end_loop.saturating_sub(linked.start)
            {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample frame layout",
                });
            }
            Ok(SampleChannelLayout::LinkedStereo {
                channel: if sample_type == 4 {
                    StereoChannel::Left
                } else {
                    StereoChannel::Right
                },
                linked_sample_id: u64::from(sample.sample_link),
            })
        }
        _ => Err(SampleLayoutError::UnsupportedType {
            sample_type: sample.sample_type,
        }),
    }
}

#[derive(Debug, Default)]
pub(super) struct SfTables {
    pub(super) presets: Vec<SfPresetHeader>,
    pub(super) preset_bags: Vec<SfBag>,
    pub(super) preset_generators: Vec<SfGenerator>,
    pub(super) instruments: Vec<SfInstrumentHeader>,
    pub(super) instrument_bags: Vec<SfBag>,
    pub(super) instrument_generators: Vec<SfGenerator>,
    pub(super) samples: Vec<SfSampleHeader>,
}

#[derive(Debug, Default)]
pub(super) struct BoundedZoneDiagnostics(Vec<SoundFontZoneDiagnostic>);

impl BoundedZoneDiagnostics {
    pub(super) fn push(&mut self, diagnostic: SoundFontZoneDiagnostic) {
        if self.0.len() < MAX_ZONE_DIAGNOSTICS {
            self.0.push(diagnostic);
        }
    }

    pub(super) fn into_inner(self) -> Vec<SoundFontZoneDiagnostic> {
        self.0
    }
}

pub(super) fn bag_generators<'a>(
    bags: &[SfBag],
    generators: &'a [SfGenerator],
    bag_index: usize,
) -> Option<&'a [SfGenerator]> {
    let bag = bags.get(bag_index)?;
    let end = bags
        .get(bag_index + 1)
        .map_or(generators.len(), |next| next.generator_index);
    if bag.generator_index <= end && end <= generators.len() {
        Some(&generators[bag.generator_index..end])
    } else {
        None
    }
}

pub(super) fn parse_materialized_zones(
    data: &[u8],
    format: SoundFontFormat,
) -> Result<(Vec<SoundFontPresetZone>, Vec<SoundFontZoneDiagnostic>), Error> {
    let tables = parse_sf_tables(data)?;
    let (mut zones, diagnostics) = materialize_tables(&tables, format)?;
    if format == SoundFontFormat::Sf3 {
        for zone in &mut zones {
            if sf3_ogg_channels(data, zone.region.sample_id) == Some(2) {
                zone.channel_layout = SampleChannelLayout::InterleavedStereo;
            }
        }
    }
    Ok((zones, diagnostics))
}

pub(super) fn materialize_tables(
    tables: &SfTables,
    format: SoundFontFormat,
) -> Result<(Vec<SoundFontPresetZone>, Vec<SoundFontZoneDiagnostic>), Error> {
    if tables.presets.is_empty() || tables.instruments.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut zones = Vec::new();
    let mut diagnostics = BoundedZoneDiagnostics::default();
    for (preset_index, preset) in tables.presets.iter().enumerate() {
        let preset_end = tables
            .presets
            .get(preset_index + 1)
            .map_or(tables.preset_bags.len(), |next| next.bag_index);
        if preset.bag_index >= preset_end || preset_end > tables.preset_bags.len() {
            diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                location: zone_location(preset, preset_index, None, None, None),
                reason: "preset bag range".into(),
            });
            continue;
        }
        let preset_global_generators = bag_generators(
            &tables.preset_bags,
            &tables.preset_generators,
            preset.bag_index,
        )
        .filter(|generators| !generators.iter().any(|generator| generator.operator == 41));
        for bag_index in preset.bag_index..preset_end {
            let bag_next = tables
                .preset_bags
                .get(bag_index + 1)
                .map_or(tables.preset_generators.len(), |bag| bag.generator_index);
            let bag = tables.preset_bags[bag_index];
            if bag.generator_index > bag_next || bag_next > tables.preset_generators.len() {
                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                    location: zone_location(preset, preset_index, Some(bag_index), None, None),
                    reason: "preset generator range".into(),
                });
                continue;
            }
            let preset_generators = &tables.preset_generators[bag.generator_index..bag_next];
            let instrument_index = preset_generators
                .iter()
                .find(|generator| generator.operator == 41)
                .map(|generator| generator.amount as usize);
            let Some(instrument_index) = instrument_index else {
                continue;
            };
            let Some(instrument) = tables.instruments.get(instrument_index) else {
                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                    location: zone_location(
                        preset,
                        preset_index,
                        Some(bag_index),
                        Some(instrument_index),
                        None,
                    ),
                    reason: "instrument index".into(),
                });
                continue;
            };
            let instrument_end = tables
                .instruments
                .get(instrument_index + 1)
                .map_or(tables.instrument_bags.len(), |next| next.bag_index);
            if instrument.bag_index >= instrument_end
                || instrument_end > tables.instrument_bags.len()
            {
                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                    location: zone_location(
                        preset,
                        preset_index,
                        Some(bag_index),
                        Some(instrument_index),
                        None,
                    ),
                    reason: "instrument bag range".into(),
                });
                continue;
            }
            let instrument_global_generators = bag_generators(
                &tables.instrument_bags,
                &tables.instrument_generators,
                instrument.bag_index,
            )
            .filter(|generators| !generators.iter().any(|generator| generator.operator == 53));
            for instrument_bag_index in instrument.bag_index..instrument_end {
                let instrument_bag = tables.instrument_bags[instrument_bag_index];
                let instrument_next = tables
                    .instrument_bags
                    .get(instrument_bag_index + 1)
                    .map_or(tables.instrument_generators.len(), |next| {
                        next.generator_index
                    });
                if instrument_bag.generator_index > instrument_next
                    || instrument_next > tables.instrument_generators.len()
                {
                    diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                        location: zone_location(
                            preset,
                            preset_index,
                            Some(bag_index),
                            Some(instrument_index),
                            Some(instrument_bag_index),
                        ),
                        reason: "instrument generator range".into(),
                    });
                    continue;
                }
                let instrument_generators =
                    &tables.instrument_generators[instrument_bag.generator_index..instrument_next];
                let sample_index = instrument_generators
                    .iter()
                    .find(|generator| generator.operator == 53)
                    .map(|generator| generator.amount as usize);
                let Some(sample_index) = sample_index else {
                    continue;
                };
                let Some(sample) = tables.samples.get(sample_index).copied() else {
                    diagnostics.push(SoundFontZoneDiagnostic::MissingSampleAt {
                        location: zone_location(
                            preset,
                            preset_index,
                            Some(bag_index),
                            Some(instrument_index),
                            Some(instrument_bag_index),
                        ),
                        sample_id: sample_index as u64,
                    });
                    continue;
                };
                let mut projection = ZoneProjection::default();
                let mut supported = true;
                for (generator_offset, generator) in preset_global_generators
                    .iter()
                    .flat_map(|generators| generators.iter())
                    .chain(preset_generators)
                    .chain(
                        instrument_global_generators
                            .iter()
                            .flat_map(|generators| generators.iter()),
                    )
                    .chain(instrument_generators)
                    .enumerate()
                {
                    if !projection.apply(*generator) {
                        diagnostics.push(SoundFontZoneDiagnostic::UnsupportedGeneratorAt {
                            location: SoundFontZoneLocation {
                                generator_index: Some(
                                    if generator_offset < preset_generators.len() {
                                        bag.generator_index + generator_offset
                                    } else {
                                        instrument_bag.generator_index + generator_offset
                                            - preset_generators.len()
                                    },
                                ),
                                ..zone_location(
                                    preset,
                                    preset_index,
                                    Some(bag_index),
                                    Some(instrument_index),
                                    Some(instrument_bag_index),
                                )
                            },
                            // Every generator acorde reads is applied, so a refused one is unknown here.
                            generator: "unknown".into(),
                        });
                        supported = false;
                    }
                }
                if !supported {
                    continue;
                }
                let location = zone_location(
                    preset,
                    preset_index,
                    Some(bag_index),
                    Some(instrument_index),
                    Some(instrument_bag_index),
                );
                let channel_layout =
                    match sample_channel_layout(&tables.samples, sample_index, format) {
                        Ok(layout) => layout,
                        Err(SampleLayoutError::UnsupportedType { sample_type }) => {
                            diagnostics.push(SoundFontZoneDiagnostic::UnsupportedSampleTypeAt {
                                location,
                                sample_id: sample_index as u64,
                                sample_type,
                            });
                            continue;
                        }
                        Err(SampleLayoutError::InvalidLink {
                            linked_sample_id,
                            reason,
                        }) => {
                            diagnostics.push(SoundFontZoneDiagnostic::InvalidSampleLinkAt {
                                location,
                                sample_id: sample_index as u64,
                                linked_sample_id,
                                reason: reason.into(),
                            });
                            continue;
                        }
                    };
                match projection.into_region(sample, sample_index as u64, format) {
                    Ok(region) => {
                        match SoundFontPresetZone::with_channel_layout(
                            preset.bank,
                            preset.program,
                            region,
                            channel_layout,
                        ) {
                            Ok(zone) => zones.push(zone),
                            Err(error) => {
                                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                                    location: zone_location(
                                        preset,
                                        preset_index,
                                        Some(bag_index),
                                        Some(instrument_index),
                                        Some(instrument_bag.generator_index),
                                    ),
                                    reason: error.to_string(),
                                })
                            }
                        }
                    }
                    Err(reason) => diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                        location: zone_location(
                            preset,
                            preset_index,
                            Some(bag_index),
                            Some(instrument_index),
                            Some(instrument_bag.generator_index),
                        ),
                        reason,
                    }),
                }
            }
        }
    }
    Ok((zones, diagnostics.into_inner()))
}

pub(super) fn zone_location(
    preset: &SfPresetHeader,
    preset_index: usize,
    preset_bag_index: Option<usize>,
    instrument_index: Option<usize>,
    instrument_bag_index: Option<usize>,
) -> SoundFontZoneLocation {
    SoundFontZoneLocation {
        bank: preset.bank,
        program: preset.program,
        preset_index,
        preset_bag_index,
        instrument_index,
        instrument_bag_index,
        generator_index: None,
    }
}

#[derive(Debug)]
pub(super) struct ZoneProjection {
    pub(super) key_min: u8,
    pub(super) key_max: u8,
    pub(super) velocity_min: u8,
    pub(super) velocity_max: u8,
    pub(super) root_key: Option<u8>,
    pub(super) fine_tune_cents: i16,
    pub(super) attenuation_db: f32,
    pub(super) start_offset: i32,
    pub(super) end_offset: i32,
    pub(super) start_loop_offset: i32,
    pub(super) end_loop_offset: i32,
    pub(super) sample_modes: u16,
    pub(super) release_timecents: Option<i16>,
}

impl Default for ZoneProjection {
    fn default() -> Self {
        Self {
            key_min: 0,
            key_max: 127,
            velocity_min: 1,
            velocity_max: 127,
            root_key: None,
            fine_tune_cents: 0,
            attenuation_db: 0.0,
            start_offset: 0,
            end_offset: 0,
            start_loop_offset: 0,
            end_loop_offset: 0,
            sample_modes: 0,
            release_timecents: None,
        }
    }
}

impl ZoneProjection {
    /// Apply generators in SoundFont inheritance order: preset global, preset local,
    /// instrument global, then instrument local. Range/root/mode values use the last supported
    /// value, while additive offsets, attenuation, and fine tune accumulate.
    pub(super) fn apply(&mut self, generator: SfGenerator) -> bool {
        match generator.operator {
            0 => {
                self.start_offset = self
                    .start_offset
                    .saturating_add(i32::from(generator.amount))
            }
            1 => self.end_offset = self.end_offset.saturating_add(i32::from(generator.amount)),
            2 => {
                self.start_loop_offset = self
                    .start_loop_offset
                    .saturating_add(i32::from(generator.amount))
            }
            3 => {
                self.end_loop_offset = self
                    .end_loop_offset
                    .saturating_add(i32::from(generator.amount))
            }
            38 => self.release_timecents = Some(generator.amount),
            41 | 53 => {}
            43 => {
                self.key_min = generator.amount as u16 as u8;
                self.key_max = (generator.amount as u16 >> 8) as u8;
            }
            44 => {
                self.velocity_min = generator.amount as u16 as u8;
                self.velocity_max = (generator.amount as u16 >> 8) as u8;
            }
            48 => self.attenuation_db += f32::from(generator.amount) / 10.0,
            52 => self.fine_tune_cents = self.fine_tune_cents.saturating_add(generator.amount),
            54 => self.sample_modes = generator.amount as u16,
            58 => self.root_key = Some(generator.amount as u16 as u8),
            _ => return false,
        }
        true
    }

    pub(super) fn into_region(
        self,
        sample: SfSampleHeader,
        sample_id: u64,
        format: SoundFontFormat,
    ) -> Result<SampleRegion, String> {
        let start = offset_frame(sample.start, self.start_offset)?;
        let end = offset_frame(sample.end, self.end_offset)?;
        if start >= end {
            return Err("sample frame range".into());
        }
        let loop_points = if self.sample_modes & 3 != 0 {
            let loop_start = offset_frame(sample.start_loop, self.start_loop_offset)?;
            let loop_end = offset_frame(sample.end_loop, self.end_loop_offset)?;
            Some(SampleLoop {
                start_frame: loop_start,
                end_frame: loop_end,
            })
        } else {
            None
        };
        // SF2 `smpl` is one shared PCM array, while SF3 maps every sample
        // header to a distinct Ogg logical stream.  SF3 regions must be
        // stream-relative before the decoder crops the selected payload.
        let (start, end, loop_points) = if format == SoundFontFormat::Sf3 {
            let normalize = |frame: u32| {
                frame
                    .checked_sub(sample.start)
                    .ok_or_else(|| "SF3 sample frame range".to_string())
            };
            let normalized_loop = loop_points
                .map(|points| {
                    Ok::<SampleLoop, String>(SampleLoop {
                        start_frame: normalize(points.start_frame)?,
                        end_frame: normalize(points.end_frame)?,
                    })
                })
                .transpose()?;
            (normalize(start)?, normalize(end)?, normalized_loop)
        } else {
            (start, end, loop_points)
        };
        Ok(SampleRegion {
            sample_id,
            start_frame: start,
            end_frame: end,
            key_min: self.key_min,
            key_max: self.key_max,
            velocity_min: self.velocity_min.max(1),
            velocity_max: self.velocity_max,
            root_key: self.root_key.unwrap_or(sample.root_key),
            fine_tune_cents: self.fine_tune_cents,
            attenuation_db: self.attenuation_db,
            sample_rate: sample.sample_rate,
            compression: match format {
                SoundFontFormat::Sf2 => SampleCompression::Pcm16,
                SoundFontFormat::Sf3 => SampleCompression::Vorbis,
            },
            loop_points,
            attack_secs: 0.0,
            decay_secs: 0.0,
            sustain_level: 1.0,
            release_secs: self
                .release_timecents
                .map_or(0.0, |value| 2.0_f32.powf(f32::from(value) / 1200.0)),
        })
    }
}

pub(super) fn offset_frame(base: u32, offset: i32) -> Result<u32, String> {
    let value = i64::from(base) + i64::from(offset);
    if value < 0 || value > i64::from(u32::MAX) {
        return Err("sample offset overflow".into());
    }
    Ok(value as u32)
}

pub(super) fn parse_sf_tables(data: &[u8]) -> Result<SfTables, Error> {
    let mut tables = SfTables::default();
    let mut pos = 12;
    while pos < data.len() {
        let (id, payload, next) = next_chunk(data, pos)?;
        if &id == b"LIST" && payload.len() >= 4 && &payload[..4] == b"pdta" {
            parse_pdta_tables(&payload[4..], &mut tables)?;
        }
        pos = next;
    }
    Ok(tables)
}

pub(super) fn parse_pdta_tables(data: &[u8], tables: &mut SfTables) -> Result<(), Error> {
    let mut pos = 0;
    while pos < data.len() {
        let (id, payload, next) = next_chunk(data, pos)?;
        match &id {
            b"phdr" => tables.presets = parse_preset_headers(payload)?,
            b"pbag" => tables.preset_bags = parse_bags(payload)?,
            b"pgen" => tables.preset_generators = parse_generators(payload)?,
            b"inst" => tables.instruments = parse_instrument_headers(payload)?,
            b"ibag" => tables.instrument_bags = parse_bags(payload)?,
            b"igen" => tables.instrument_generators = parse_generators(payload)?,
            b"shdr" => tables.samples = parse_sample_headers(payload)?,
            _ => {}
        }
        pos = next;
    }
    Ok(())
}

pub(super) fn next_chunk(data: &[u8], pos: usize) -> Result<([u8; 4], &[u8], usize), Error> {
    if data.len().saturating_sub(pos) < 8 {
        return Err(Error::Truncated);
    }
    let id = [data[pos], data[pos + 1], data[pos + 2], data[pos + 3]];
    let len =
        u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
    let start = pos + 8;
    let end = start.checked_add(len).ok_or(Error::Truncated)?;
    let next = end.checked_add(len & 1).ok_or(Error::Truncated)?;
    if end > data.len() || next > data.len() {
        return Err(Error::Truncated);
    }
    Ok((id, &data[start..end], next))
}

pub(super) fn parse_preset_headers(data: &[u8]) -> Result<Vec<SfPresetHeader>, Error> {
    const RECORD: usize = 38;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(data.len() / RECORD - 1)
        .map(|record| SfPresetHeader {
            program: u16::from_le_bytes([record[20], record[21]]),
            bank: u16::from_le_bytes([record[22], record[23]]),
            bag_index: usize::from(u16::from_le_bytes([record[24], record[25]])),
        })
        .collect())
}

pub(super) fn parse_instrument_headers(data: &[u8]) -> Result<Vec<SfInstrumentHeader>, Error> {
    const RECORD: usize = 22;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(data.len() / RECORD - 1)
        .map(|record| SfInstrumentHeader {
            bag_index: usize::from(u16::from_le_bytes([record[20], record[21]])),
        })
        .collect())
}

pub(super) fn parse_bags(data: &[u8]) -> Result<Vec<SfBag>, Error> {
    if data.len() < 4 || !data.len().is_multiple_of(4) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|record| SfBag {
            generator_index: usize::from(u16::from_le_bytes([record[0], record[1]])),
        })
        .collect())
}

pub(super) fn parse_generators(data: &[u8]) -> Result<Vec<SfGenerator>, Error> {
    if data.len() < 4 || !data.len().is_multiple_of(4) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|record| SfGenerator {
            operator: u16::from_le_bytes([record[0], record[1]]),
            amount: i16::from_le_bytes([record[2], record[3]]),
        })
        .collect())
}

pub(super) fn parse_sample_headers(data: &[u8]) -> Result<Vec<SfSampleHeader>, Error> {
    const RECORD: usize = 46;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(data.len() / RECORD - 1)
        .map(|record| SfSampleHeader {
            start: u32::from_le_bytes([record[20], record[21], record[22], record[23]]),
            end: u32::from_le_bytes([record[24], record[25], record[26], record[27]]),
            start_loop: u32::from_le_bytes([record[28], record[29], record[30], record[31]]),
            end_loop: u32::from_le_bytes([record[32], record[33], record[34], record[35]]),
            sample_rate: u32::from_le_bytes([record[36], record[37], record[38], record[39]]),
            root_key: record[40],
            sample_link: u16::from_le_bytes([record[42], record[43]]),
            sample_type: u16::from_le_bytes([record[44], record[45]]),
        })
        .collect())
}

pub(super) fn parse_pdta(data: &[u8], presets: &mut Vec<SoundFontPreset>) -> Result<(), Error> {
    let mut pos = 0;
    while pos < data.len() {
        if data.len() - pos < 8 {
            return Err(Error::Truncated);
        }
        let len = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        let start = pos + 8;
        let end = start.checked_add(len).ok_or(Error::Truncated)?;
        if end > data.len() {
            return Err(Error::Truncated);
        }
        if &data[pos..pos + 4] == b"phdr" {
            parse_presets(&data[start..end], presets)?;
        }
        pos = end + (len & 1);
    }
    Ok(())
}

pub(super) fn parse_presets(data: &[u8], presets: &mut Vec<SoundFontPreset>) -> Result<(), Error> {
    const RECORD: usize = 38;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    let count = data.len() / RECORD;
    if count > MAX_PRESETS + 1 {
        return Err(Error::TooManyPresets(count));
    }
    for record in data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(count.saturating_sub(1))
    {
        let name_end = record[..20].iter().position(|b| *b == 0).unwrap_or(20);
        let name = String::from_utf8_lossy(&record[..name_end])
            .trim()
            .to_owned();
        let program = u16::from_le_bytes([record[20], record[21]]);
        let bank = u16::from_le_bytes([record[22], record[23]]);
        presets.push(SoundFontPreset {
            bank,
            program,
            name,
        });
        if presets.len() > MAX_PRESETS {
            return Err(Error::TooManyPresets(presets.len()));
        }
    }
    Ok(())
}
