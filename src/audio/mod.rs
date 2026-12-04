pub mod analysis;
pub mod decoder;

pub const TARGET_SAMPLE_RATE: u32 = 44_100;

#[derive(Clone)]
pub struct TrackData {
    pub id: u64,
    #[allow(dead_code)]
    pub path: std::path::PathBuf,
    pub name: String,
    /// Interleaved stereo f32 samples at TARGET_SAMPLE_RATE (44100 Hz)
    pub samples: std::sync::Arc<Vec<f32>>,
    /// Number of stereo frames (samples.len() / 2)
    pub num_frames: usize,
    pub duration_secs: f64,
    /// Detected or user-overridden BPM
    pub bpm: f32,
    #[allow(dead_code)]
    pub detected_bpm: f32,
    /// First strong beat offset in frames
    #[allow(dead_code)]
    pub beat_offset_frames: usize,
    /// Cue-in / cue-out in frames (trimmed silence)
    pub cue_in_frames: usize,
    pub cue_out_frames: usize,
    /// Downsampled (min, max) mono peaks for UI waveform rendering
    pub waveform_peaks: Vec<(f32, f32)>,
}
