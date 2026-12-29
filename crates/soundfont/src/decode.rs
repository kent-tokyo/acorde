//! Sample decoding (SF2 PCM and SF3 Vorbis) and rendering of scheduled actions.
use super::*;

/// Decode one validated SoundFont region into PCM with buffer-relative loop coordinates.
///
/// SF2 reads exactly the region's source-frame interval. Feature-enabled SF3 first decodes the
/// Ogg payload and then applies the same bounded crop. `channels` is supplied by the host or
/// materialized sample metadata because the provider-neutral region does not own channel count.
pub fn decode_sample_region(
    data: &[u8],
    region: SampleRegion,
    channels: u8,
) -> Result<DecodedSampleRegion, Error> {
    validate_sample_region(&region)?;
    match region.compression {
        SampleCompression::Pcm16 => DecodedSampleRegion::new(
            region.clone(),
            decode_sf2_pcm16(
                data,
                usize::try_from(region.start_frame).map_err(|_| Error::InvalidSample)?,
                usize::try_from(region.end_frame).map_err(|_| Error::InvalidSample)?,
                region.sample_rate,
                channels,
            )?,
        ),
        SampleCompression::Vorbis => {
            let full_sample = decode_sf3_vorbis(data, region.sample_rate, channels)?;
            DecodedSampleRegion::from_full_sample(region, &full_sample)
        }
    }
}

/// Decode a region from a [`MaterializedSoundFontAsset`] snapshot.
///
/// Unlike the backward-compatible [`decode_sample_region`] convenience helper,
/// this resolves an SF3 Ogg logical stream by the region's materialized
/// `sample_id`. Use [`ResolvedPresetZoneMetadata::decode_sample_region`] when
/// a serialized snapshot is the only provider data available.
pub fn decode_materialized_sample_region(
    data: &[u8],
    region: SampleRegion,
    channels: u8,
) -> Result<DecodedSampleRegion, Error> {
    validate_sample_region(&region)?;
    match region.compression {
        SampleCompression::Pcm16 => decode_sample_region(data, region, channels),
        SampleCompression::Vorbis => {
            let full_sample =
                decode_sf3_vorbis_sample(data, region.sample_id, region.sample_rate, channels)?;
            DecodedSampleRegion::from_full_sample(region, &full_sample)
        }
    }
}

/// Decode an interleaved little-endian PCM16 sample from an SF2 `smpl` chunk.
///
/// `start_frame..end_frame` is half-open. The SF2 container and sample data are supplied by
/// the host, so this dependency-free path does not read files or bundle assets.
pub fn decode_sf2_pcm16(
    data: &[u8],
    start_frame: usize,
    end_frame: usize,
    sample_rate: u32,
    channels: u8,
) -> Result<DecodedSample, Error> {
    if sample_rate == 0 || !(1..=2).contains(&channels) || start_frame >= end_frame {
        return Err(Error::InvalidSample);
    }
    let bytes = find_riff_chunk(data, b"smpl").ok_or(Error::InvalidHeader)?;
    let frame_bytes = usize::from(channels) * 2;
    let start = start_frame
        .checked_mul(frame_bytes)
        .ok_or(Error::SampleTooLarge(start_frame))?;
    let end = end_frame
        .checked_mul(frame_bytes)
        .ok_or(Error::SampleTooLarge(end_frame))?;
    if end > bytes.len() || start >= end {
        return Err(Error::Truncated);
    }
    let pcm = bytes[start..end]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    DecodedSample::new(sample_rate, channels, pcm)
}

/// Decode an SF3 Vorbis payload when the separately licensed `sf3-vorbis` feature is enabled.
#[cfg(feature = "sf3-vorbis")]
pub fn decode_sf3_vorbis(
    data: &[u8],
    sample_rate: u32,
    channels: u8,
) -> Result<DecodedSample, Error> {
    decode_sf3_vorbis_sample(data, 0, sample_rate, channels)
}

/// Decode the Ogg/Vorbis stream identified by a materialized SF3 sample ID.
///
/// SF3 stores one Ogg logical stream per sample header.  This keeps callers from
/// accidentally decoding sample zero for every materialized region.
#[cfg(feature = "sf3-vorbis")]
pub fn decode_sf3_vorbis_sample(
    data: &[u8],
    sample_id: u64,
    sample_rate: u32,
    channels: u8,
) -> Result<DecodedSample, Error> {
    use std::io::Cursor;
    if sample_rate == 0 || !(1..=2).contains(&channels) {
        return Err(Error::InvalidSample);
    }
    let payload = find_ogg_payload_at(data, sample_id).ok_or(Error::InvalidHeader)?;
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(payload))
        .map_err(|_| Error::Decode("invalid SF3 Vorbis stream".to_string()))?;
    if reader.ident_hdr.audio_channels != channels
        || reader.ident_hdr.audio_sample_rate != sample_rate
    {
        return Err(Error::InvalidSample);
    }
    let mut pcm = Vec::new();
    while let Some(packet) = reader
        .read_dec_packet_itl()
        .map_err(|_| Error::Decode("SF3 Vorbis decode failed".to_string()))?
    {
        pcm.extend(packet);
        if pcm.len() / usize::from(channels) > MAX_DECODED_FRAMES {
            return Err(Error::SampleTooLarge(MAX_DECODED_FRAMES + 1));
        }
    }
    DecodedSample::new(sample_rate, channels, pcm)
}

/// SF3 decoding is intentionally unavailable unless a licensed Vorbis provider is selected.
#[cfg(not(feature = "sf3-vorbis"))]
pub fn decode_sf3_vorbis(
    _data: &[u8],
    _sample_rate: u32,
    _channels: u8,
) -> Result<DecodedSample, Error> {
    Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
}

/// See [`decode_sf3_vorbis_sample`]. This explicit fallback preserves the
/// feature-gated compression boundary for callers that retain sample IDs.
#[cfg(not(feature = "sf3-vorbis"))]
pub fn decode_sf3_vorbis_sample(
    _data: &[u8],
    _sample_id: u64,
    _sample_rate: u32,
    _channels: u8,
) -> Result<DecodedSample, Error> {
    Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
}

pub(super) fn find_riff_chunk<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    if data.len() < 12 || &data[..4] != b"RIFF" {
        return None;
    }
    find_chunk_in_range(&data[12..], wanted)
}

pub(super) fn find_chunk_in_range<'a>(mut data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    while data.len() >= 8 {
        let id = &data[..4];
        let len = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
        let end = 8usize.checked_add(len)?;
        if end > data.len() {
            return None;
        }
        let payload = &data[8..end];
        if id == wanted {
            return Some(payload);
        }
        if id == b"LIST"
            && payload.len() >= 4
            && let Some(found) = find_chunk_in_range(&payload[4..], wanted)
        {
            return Some(found);
        }
        data = &data[end + (len & 1).min(data.len().saturating_sub(end))..];
    }
    None
}

pub(super) fn ogg_payload_end(data: &[u8], start: usize) -> Option<usize> {
    let mut offset = start;
    let mut serial = None;
    loop {
        let header_end = offset.checked_add(27)?;
        if header_end > data.len() || &data[offset..offset + 4] != b"OggS" {
            return None;
        }
        if data[offset + 4] != 0 {
            return None;
        }
        let page_serial = u32::from_le_bytes(data[offset + 14..offset + 18].try_into().ok()?);
        let segment_count = usize::from(data[offset + 26]);
        let lacing_end = header_end.checked_add(segment_count)?;
        if lacing_end > data.len() {
            return None;
        }
        let payload_len = data[header_end..lacing_end]
            .iter()
            .try_fold(0usize, |sum, segment| {
                sum.checked_add(usize::from(*segment))
            })?;
        let page_end = lacing_end.checked_add(payload_len)?;
        if page_end > data.len() {
            return None;
        }
        if serial.is_none() {
            serial = Some(page_serial);
        }
        if Some(page_serial) != serial {
            return None;
        }
        if data[offset + 5] & 0x04 != 0 {
            return Some(page_end);
        }
        offset = page_end;
        if &data[offset..].get(..4)? != b"OggS" {
            return None;
        }
    }
}

pub(super) fn find_ogg_payload_at(data: &[u8], sample_id: u64) -> Option<&[u8]> {
    let sample_id = usize::try_from(sample_id).ok()?;
    let mut search_from = 0;
    for current_id in 0..=sample_id {
        let relative_start = data[search_from..]
            .windows(4)
            .position(|window| window == b"OggS")?;
        let start = search_from.checked_add(relative_start)?;
        let end = ogg_payload_end(data, start)?;
        if current_id == sample_id {
            return Some(&data[start..end]);
        }
        search_from = end;
    }
    None
}

/// Read the channel count from an SF3 Ogg/Vorbis identification packet without
/// invoking a codec. It is used only to describe materialized metadata; actual
/// decoding remains behind the `sf3-vorbis` feature.
pub(super) fn sf3_ogg_channels(data: &[u8], sample_id: u64) -> Option<u8> {
    let payload = find_ogg_payload_at(data, sample_id)?;
    let header = payload
        .windows(7)
        .position(|window| window == b"\x01vorbis")?;
    payload
        .get(header + 11)
        .copied()
        .filter(|channels| (1..=2).contains(channels))
}

/// Render one scheduled sample action into deterministic interleaved PCM16 frames.
pub fn render_sample_action(
    sample: &DecodedSample,
    action: &SampleAction,
    output_rate: u32,
) -> Result<Vec<i16>, Error> {
    if output_rate == 0 {
        return Err(Error::InvalidConfig);
    }
    let SampleAction::Start {
        sample_id,
        parameters,
        event,
        ..
    } = action
    else {
        return Ok(Vec::new());
    };
    if *sample_id == 0 || event.duration_secs < 0.0 || !event.duration_secs.is_finite() {
        return Err(Error::InvalidEvent);
    }
    let channels = usize::from(sample.channels);
    if !(1..=2).contains(&channels) || !sample.pcm_i16.len().is_multiple_of(channels) {
        return Err(Error::InvalidSample);
    }
    let frames = (event.duration_secs * f64::from(output_rate)).ceil() as usize;
    let frames = frames.min(MAX_DECODED_FRAMES);
    let source_frames = sample.pcm_i16.len() / channels;
    let ratio = f64::from(sample.sample_rate) * f64::from(parameters.playback_rate_ratio)
        / f64::from(output_rate);
    if source_frames == 0 || !ratio.is_finite() || ratio <= 0.0 || !parameters.gain.is_finite() {
        return Err(Error::InvalidSample);
    }
    let mut output = Vec::with_capacity(frames * channels);
    let loop_range = parameters.loop_points.and_then(|points| {
        let start = usize::try_from(points.start_frame).ok()?;
        let end = usize::try_from(points.end_frame).ok()?;
        (start < end && end <= source_frames).then_some((start, end))
    });
    for frame in 0..frames {
        let mut source = frame as f64 * ratio;
        if let Some((loop_start, loop_end)) = loop_range
            && source >= loop_end as f64
        {
            source = loop_start as f64
                + (source - loop_start as f64).rem_euclid((loop_end - loop_start) as f64);
        }
        if source >= source_frames as f64 {
            output.extend(std::iter::repeat_n(0, channels));
            continue;
        }
        let source_frame = source as usize;
        let fraction = (source - source_frame as f64) as f32;
        let next_frame = match loop_range {
            Some((loop_start, loop_end)) if source_frame + 1 == loop_end => Some(loop_start),
            _ if source_frame + 1 < source_frames => Some(source_frame + 1),
            _ => None,
        };
        let t = frame as f32 / output_rate as f32;
        let envelope = if parameters.attack_secs > 0.0 && t < parameters.attack_secs {
            t / parameters.attack_secs
        } else if parameters.decay_secs > 0.0 && t < parameters.attack_secs + parameters.decay_secs
        {
            1.0 - (1.0 - parameters.sustain_level)
                * ((t - parameters.attack_secs) / parameters.decay_secs)
        } else {
            parameters.sustain_level
        };
        for channel in 0..channels {
            let current = f32::from(sample.pcm_i16[source_frame * channels + channel]);
            let next = next_frame
                .map(|index| f32::from(sample.pcm_i16[index * channels + channel]))
                .unwrap_or(0.0);
            let value = (current + (next - current) * fraction) * parameters.gain * envelope;
            output.push(value.clamp(-32768.0, 32767.0).round() as i16);
        }
    }
    Ok(output)
}

/// Render an action against a [`DecodedSampleRegion`] using its normalized loop coordinates.
pub fn render_sample_region_action(
    sample_region: &DecodedSampleRegion,
    action: &SampleAction,
    output_rate: u32,
) -> Result<Vec<i16>, Error> {
    let normalized = sample_region.normalize_action(action)?;
    render_sample_action(&sample_region.sample, &normalized, output_rate)
}
