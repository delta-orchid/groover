use std::fs::File;
use std::io::{BufWriter, Write};
use std::mem::MaybeUninit;
use std::path::Path;
use std::sync::Arc;

use mp3lame_encoder::{Bitrate, Builder, InterleavedPcm, Quality};

use crate::audio::TARGET_SAMPLE_RATE;
use crate::mix::timeline::MixTimeline;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mp3Bitrate {
    Kbps192,
    Kbps256,
    Kbps320,
}

impl Mp3Bitrate {
    pub const ALL: [Mp3Bitrate; 3] = [
        Mp3Bitrate::Kbps192,
        Mp3Bitrate::Kbps256,
        Mp3Bitrate::Kbps320,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Mp3Bitrate::Kbps192 => "192 kbps",
            Mp3Bitrate::Kbps256 => "256 kbps",
            Mp3Bitrate::Kbps320 => "320 kbps",
        }
    }

    fn to_lame_bitrate(self) -> Bitrate {
        match self {
            Mp3Bitrate::Kbps192 => Bitrate::Kbps192,
            Mp3Bitrate::Kbps256 => Bitrate::Kbps256,
            Mp3Bitrate::Kbps320 => Bitrate::Kbps320,
        }
    }
}

/// Export a `MixTimeline` to an MP3 file, invoking `on_progress(0.0..=1.0)` periodically.
pub fn export_mix_to_mp3<F>(
    timeline: &Arc<MixTimeline>,
    output_path: &Path,
    bitrate: Mp3Bitrate,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(f32),
{
    if timeline.total_frames == 0 {
        return Err("Timeline is empty".to_string());
    }

    let mut builder = Builder::new().ok_or_else(|| "Failed to init LAME builder".to_string())?;
    builder
        .set_num_channels(2)
        .map_err(|e| format!("LAME channels error: {:?}", e))?;
    builder
        .set_sample_rate(TARGET_SAMPLE_RATE)
        .map_err(|e| format!("LAME sample rate error: {:?}", e))?;
    builder
        .set_brate(bitrate.to_lame_bitrate())
        .map_err(|e| format!("LAME bitrate error: {:?}", e))?;
    builder
        .set_quality(Quality::Best)
        .map_err(|e| format!("LAME quality error: {:?}", e))?;

    let mut encoder = builder
        .build()
        .map_err(|e| format!("Failed to build LAME encoder: {:?}", e))?;

    let file = File::create(output_path)
        .map_err(|e| format!("Failed to create {}: {}", output_path.display(), e))?;
    let mut writer = BufWriter::with_capacity(64 * 1024, file);

    let chunk_frames = 4096;
    let mut pcm_f32 = vec![0.0_f32; chunk_frames * 2];
    let mut pcm_i16 = vec![0_i16; chunk_frames * 2];
    let mut mp3_buf: Vec<MaybeUninit<u8>> =
        vec![MaybeUninit::uninit(); mp3lame_encoder::max_required_buffer_size(chunk_frames)];

    let mut cursor = 0;
    let mut last_reported = -1.0_f32;
    while cursor < timeline.total_frames {
        let frames = (timeline.total_frames - cursor).min(chunk_frames);
        let slice_f32 = &mut pcm_f32[..frames * 2];
        timeline.render_block(cursor, slice_f32);

        for (i, &s) in slice_f32.iter().enumerate() {
            pcm_i16[i] = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        }

        let input = InterleavedPcm(&pcm_i16[..frames * 2]);
        let encoded_len = encoder
            .encode(input, &mut mp3_buf)
            .map_err(|e| format!("MP3 encode error: {:?}", e))?;

        let bytes = unsafe {
            std::slice::from_raw_parts(mp3_buf.as_ptr() as *const u8, encoded_len)
        };
        writer
            .write_all(bytes)
            .map_err(|e| format!("File write error: {}", e))?;

        cursor += frames;
        let progress = cursor as f32 / timeline.total_frames as f32;
        if progress - last_reported >= 0.01 {
            last_reported = progress;
            on_progress(progress);
        }
    }

    let flush_len = encoder
        .flush::<mp3lame_encoder::FlushNoGap>(&mut mp3_buf)
        .map_err(|e| format!("MP3 flush error: {:?}", e))?;
    let flush_bytes =
        unsafe { std::slice::from_raw_parts(mp3_buf.as_ptr() as *const u8, flush_len) };
    writer
        .write_all(flush_bytes)
        .map_err(|e| format!("File flush write error: {}", e))?;
    writer
        .flush()
        .map_err(|e| format!("File flush error: {}", e))?;

    on_progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::TrackData;
    use crate::mix::timeline::{MixPlan, MixTimeline};

    #[test]
    fn test_mp3_export_smoke() {
        let n = TARGET_SAMPLE_RATE as usize * 2;
        let samples: Vec<f32> = (0..n * 2)
            .map(|i| (i as f32 * 0.03).sin() * 0.4)
            .collect();
        let track = TrackData {
            id: 1,
            path: std::path::PathBuf::from("test.wav"),
            name: "test.wav".to_string(),
            samples: Arc::new(samples),
            num_frames: n,
            duration_secs: 2.0,
            bpm: 120.0,
            detected_bpm: 120.0,
            beat_offset_frames: 0,
            cue_in_frames: 0,
            cue_out_frames: n,
            waveform_peaks: vec![(-0.4, 0.4); 100],
        };
        let mut plan = MixPlan::new();
        plan.tracks.push(track);
        let tl = Arc::new(MixTimeline::build(&plan));

        let tmp = std::env::temp_dir().join("groover_test_export.mp3");
        export_mix_to_mp3(&tl, &tmp, Mp3Bitrate::Kbps192, |_| {}).unwrap();
        let meta = std::fs::metadata(&tmp).unwrap();
        assert!(meta.len() > 1000, "Exported MP3 is too small: {}", meta.len());
        let _ = std::fs::remove_file(&tmp);
    }
}
