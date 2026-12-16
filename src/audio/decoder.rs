use std::fs::File;
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::TARGET_SAMPLE_RATE;

/// Decode an MP3 or WAV file into interleaved stereo f32 samples at TARGET_SAMPLE_RATE.
pub fn decode_audio_file(path: &Path) -> Result<Vec<f32>, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Unsupported or invalid audio format: {}", e))?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "No audio track found in file".to_string())?;
    let track_id = track.id;
    let codec_params = track.codec_params.clone();

    let src_sample_rate = codec_params
        .sample_rate
        .ok_or_else(|| "Unknown sample rate".to_string())?;
    let src_channels = codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(2);

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Failed to create decoder: {}", e))?;

    let capacity_frames = codec_params.n_frames.unwrap_or(0) as usize;
    let mut stereo_samples: Vec<f32> = Vec::with_capacity(capacity_frames * 2);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(format!("Error reading packet: {}", e)),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(format!("Decode error: {}", e)),
        };

        let spec = *decoded.spec();
        let ch_count = spec.channels.count().max(1);
        let frames = decoded.frames();

        if sample_buf.is_none() || sample_buf.as_ref().unwrap().capacity() < frames * ch_count {
            sample_buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }

        let buf = sample_buf.as_mut().unwrap();
        buf.copy_interleaved_ref(decoded);
        let raw = buf.samples();

        if ch_count == 1 {
            for &s in raw {
                stereo_samples.push(s);
                stereo_samples.push(s);
            }
        } else if ch_count == 2 {
            stereo_samples.extend_from_slice(raw);
        } else {
            // Downmix >2 channels by taking first two channels
            for chunk in raw.chunks_exact(ch_count) {
                stereo_samples.push(chunk[0]);
                stereo_samples.push(chunk[1]);
            }
        }
    }

    if stereo_samples.is_empty() {
        return Err("Decoded audio is empty".to_string());
    }

    let _ = src_channels;
    if src_sample_rate != TARGET_SAMPLE_RATE {
        Ok(resample_stereo(&stereo_samples, src_sample_rate, TARGET_SAMPLE_RATE))
    } else {
        Ok(stereo_samples)
    }
}

/// Linear/cubic-interpolated stereo resampler from `src_rate` to `dst_rate`.
pub fn resample_stereo(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || input.len() < 4 {
        return input.to_vec();
    }
    let src_frames = input.len() / 2;
    let ratio = src_rate as f64 / dst_rate as f64;
    let dst_frames = ((src_frames as f64) / ratio).ceil() as usize;
    let mut out = vec![0.0_f32; dst_frames * 2];

    for (i, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;

        let i0 = idx.min(src_frames - 1);
        let i1 = (idx + 1).min(src_frames - 1);

        frame[0] = input[i0 * 2] * (1.0 - frac) + input[i1 * 2] * frac;
        frame[1] = input[i0 * 2 + 1] * (1.0 - frac) + input[i1 * 2 + 1] * frac;
    }

    out
}
