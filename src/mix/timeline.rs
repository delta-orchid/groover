use std::collections::HashMap;
use std::sync::Arc;

use rand::seq::SliceRandom;
use rand::thread_rng;

use crate::audio::{TrackData, TARGET_SAMPLE_RATE};
use crate::dsp::timestretch::time_stretch_ramp;
use crate::dsp::transitions::{render_transition, TransitionStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixingMode {
    Manual,
    FilenameAsc,
    FilenameDesc,
    BpmAsc,
    BpmDesc,
    BpmSmooth,
    Shuffle,
}

impl MixingMode {
    pub const ALL: [MixingMode; 7] = [
        MixingMode::Manual,
        MixingMode::FilenameAsc,
        MixingMode::FilenameDesc,
        MixingMode::BpmAsc,
        MixingMode::BpmDesc,
        MixingMode::BpmSmooth,
        MixingMode::Shuffle,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            MixingMode::Manual => "Manual Order",
            MixingMode::FilenameAsc => "Filename (A-Z)",
            MixingMode::FilenameDesc => "Filename (Z-A)",
            MixingMode::BpmAsc => "BPM (Low -> High)",
            MixingMode::BpmDesc => "BPM (High -> Low)",
            MixingMode::BpmSmooth => "BPM (Smooth Nearest)",
            MixingMode::Shuffle => "Shuffle",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TransitionConfig {
    pub style: TransitionStyle,
    pub beats: u32,
}

impl Default for TransitionConfig {
    fn default() -> Self {
        Self {
            style: TransitionStyle::BassSwap,
            beats: 16,
        }
    }
}

pub struct MixPlan {
    pub tracks: Vec<TrackData>,
    pub mode: MixingMode,
    pub default_transition: TransitionConfig,
    /// Per-pair overrides keyed by (outgoing_track_id, incoming_track_id)
    pub overrides: HashMap<(u64, u64), TransitionConfig>,
}

impl MixPlan {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            mode: MixingMode::BpmSmooth,
            default_transition: TransitionConfig::default(),
            overrides: HashMap::new(),
        }
    }

    pub fn transition_for(&self, out_id: u64, in_id: u64) -> TransitionConfig {
        self.overrides
            .get(&(out_id, in_id))
            .copied()
            .unwrap_or(self.default_transition)
    }

    pub fn apply_mixing_mode(&mut self) {
        match self.mode {
            MixingMode::Manual => {}
            MixingMode::FilenameAsc => {
                self.tracks
                    .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            }
            MixingMode::FilenameDesc => {
                self.tracks
                    .sort_by(|a, b| b.name.to_lowercase().cmp(&a.name.to_lowercase()));
            }
            MixingMode::BpmAsc => {
                self.tracks
                    .sort_by(|a, b| a.bpm.partial_cmp(&b.bpm).unwrap_or(std::cmp::Ordering::Equal));
            }
            MixingMode::BpmDesc => {
                self.tracks
                    .sort_by(|a, b| b.bpm.partial_cmp(&a.bpm).unwrap_or(std::cmp::Ordering::Equal));
            }
            MixingMode::BpmSmooth => {
                if self.tracks.len() > 2 {
                    // Nearest-neighbor BPM chaining starting from lowest BPM
                    self.tracks.sort_by(|a, b| {
                        a.bpm.partial_cmp(&b.bpm).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let mut remaining = std::mem::take(&mut self.tracks);
                    let mut ordered = Vec::with_capacity(remaining.len());
                    ordered.push(remaining.remove(0));
                    while !remaining.is_empty() {
                        let last_bpm = ordered.last().unwrap().bpm;
                        let (best_idx, _) = remaining
                            .iter()
                            .enumerate()
                            .min_by(|(_, a), (_, b)| {
                                (a.bpm - last_bpm)
                                    .abs()
                                    .partial_cmp(&(b.bpm - last_bpm).abs())
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .unwrap();
                        ordered.push(remaining.remove(best_idx));
                    }
                    self.tracks = ordered;
                }
            }
            MixingMode::Shuffle => {
                let mut rng = thread_rng();
                self.tracks.shuffle(&mut rng);
            }
        }
    }
}

/// A precomputed segment in the mix timeline.
#[derive(Clone)]
pub enum TimelineSegment {
    /// Direct playback from a track's PCM buffer
    TrackBody {
        track_idx: usize,
        track_name: String,
        samples: Arc<Vec<f32>>,
        src_start_frame: usize,
        timeline_start_frame: usize,
        num_frames: usize,
    },
    /// Pre-rendered beatmatched transition overlap between two tracks
    Transition {
        style: TransitionStyle,
        beats: u32,
        timeline_start_frame: usize,
        num_frames: usize,
        samples: Arc<Vec<f32>>,
    },
}

impl TimelineSegment {
    pub fn start_frame(&self) -> usize {
        match self {
            TimelineSegment::TrackBody {
                timeline_start_frame, ..
            } => *timeline_start_frame,
            TimelineSegment::Transition {
                timeline_start_frame, ..
            } => *timeline_start_frame,
        }
    }

    pub fn num_frames(&self) -> usize {
        match self {
            TimelineSegment::TrackBody { num_frames, .. } => *num_frames,
            TimelineSegment::Transition { num_frames, .. } => *num_frames,
        }
    }

    pub fn end_frame(&self) -> usize {
        self.start_frame() + self.num_frames()
    }
}

/// Deterministic, lock-free-readable mix timeline.
pub struct MixTimeline {
    pub segments: Vec<TimelineSegment>,
    pub total_frames: usize,
    /// Track start frames for skip prev/next & UI markers
    pub track_starts: Vec<usize>,
}

impl MixTimeline {
    pub fn empty() -> Self {
        Self {
            segments: Vec::new(),
            total_frames: 0,
            track_starts: Vec::new(),
        }
    }

    pub fn build(plan: &MixPlan) -> Self {
        if plan.tracks.is_empty() {
            return Self::empty();
        }

        let mut segments = Vec::new();
        let mut track_starts = Vec::with_capacity(plan.tracks.len());
        let mut cursor_frame: usize = 0;

        // Track how many frames were consumed from the start of the current track by the previous transition
        let mut prev_consumed_in_frames: usize = 0;

        for i in 0..plan.tracks.len() {
            let track = &plan.tracks[i];
            let cue_in = track.cue_in_frames.min(track.num_frames);
            let cue_out = track.cue_out_frames.clamp(cue_in, track.num_frames);
            let body_start = (cue_in + prev_consumed_in_frames).min(cue_out);

            track_starts.push(cursor_frame);

            if i + 1 < plan.tracks.len() {
                let next_track = &plan.tracks[i + 1];
                let cfg = plan.transition_for(track.id, next_track.id);

                // Compute transition duration in frames based on average BPM
                let avg_bpm = 0.5 * (track.bpm + next_track.bpm).max(60.0);
                let desired_trans_frames =
                    ((cfg.beats as f64 * 60.0 / avg_bpm as f64) * TARGET_SAMPLE_RATE as f64) as usize;

                let avail_a = cue_out.saturating_sub(body_start);
                let next_cue_in = next_track.cue_in_frames.min(next_track.num_frames);
                let next_cue_out = next_track.cue_out_frames.clamp(next_cue_in, next_track.num_frames);
                let avail_b = next_cue_out.saturating_sub(next_cue_in);

                // Cap transition to at most 40% of either track's available length
                let max_trans = (avail_a * 2 / 5).min(avail_b * 2 / 5);
                let trans_frames = desired_trans_frames.min(max_trans);

                let body_frames = avail_a.saturating_sub(trans_frames);
                if body_frames > 0 {
                    segments.push(TimelineSegment::TrackBody {
                        track_idx: i,
                        track_name: track.name.clone(),
                        samples: Arc::clone(&track.samples),
                        src_start_frame: body_start,
                        timeline_start_frame: cursor_frame,
                        num_frames: body_frames,
                    });
                    cursor_frame += body_frames;
                }

                if trans_frames > 0 {
                    let out_slice_start = (body_start + body_frames) * 2;
                    let out_slice_end = ((body_start + body_frames + trans_frames) * 2)
                        .min(track.samples.len());
                    let in_slice_start = next_cue_in * 2;
                    let in_slice_end =
                        ((next_cue_in + trans_frames) * 2).min(next_track.samples.len());

                    let raw_a = &track.samples[out_slice_start..out_slice_end];
                    let raw_b = &next_track.samples[in_slice_start..in_slice_end];

                    // Beatmatch tempo ramp: Track A ramps 1.0 -> bpm_b/bpm_a; Track B ramps bpm_a/bpm_b -> 1.0
                    let ratio_a_end = (next_track.bpm / track.bpm.max(40.0)).clamp(0.75, 1.35);
                    let ratio_b_start = (track.bpm / next_track.bpm.max(40.0)).clamp(0.75, 1.35);

                    let stretched_a = time_stretch_ramp(raw_a, 1.0, ratio_a_end, trans_frames);
                    let stretched_b = time_stretch_ramp(raw_b, ratio_b_start, 1.0, trans_frames);

                    let mixed = render_transition(
                        &stretched_a,
                        &stretched_b,
                        trans_frames,
                        cfg.style,
                        track.bpm,
                    );

                    segments.push(TimelineSegment::Transition {
                        style: cfg.style,
                        beats: cfg.beats,
                        timeline_start_frame: cursor_frame,
                        num_frames: trans_frames,
                        samples: Arc::new(mixed),
                    });
                    cursor_frame += trans_frames;
                    prev_consumed_in_frames = trans_frames;
                } else {
                    prev_consumed_in_frames = 0;
                }
            } else {
                // Last track: play to cue_out
                let body_frames = cue_out.saturating_sub(body_start);
                if body_frames > 0 {
                    segments.push(TimelineSegment::TrackBody {
                        track_idx: i,
                        track_name: track.name.clone(),
                        samples: Arc::clone(&track.samples),
                        src_start_frame: body_start,
                        timeline_start_frame: cursor_frame,
                        num_frames: body_frames,
                    });
                    cursor_frame += body_frames;
                }
            }
        }

        Self {
            segments,
            total_frames: cursor_frame,
            track_starts,
        }
    }

    /// Render `out_stereo.len() / 2` frames starting at `start_frame` into `out_stereo`.
    /// Completely allocation-free and safe for real-time audio callbacks.
    pub fn render_block(&self, start_frame: usize, out_stereo: &mut [f32]) {
        out_stereo.fill(0.0);
        let req_frames = out_stereo.len() / 2;
        if req_frames == 0 || start_frame >= self.total_frames {
            return;
        }
        let req_end = start_frame + req_frames;

        for seg in &self.segments {
            let seg_start = seg.start_frame();
            let seg_end = seg.end_frame();
            if seg_end <= start_frame || seg_start >= req_end {
                continue;
            }

            let overlap_start = start_frame.max(seg_start);
            let overlap_end = req_end.min(seg_end);
            let count = overlap_end - overlap_start;

            let out_offset = (overlap_start - start_frame) * 2;
            let seg_offset = overlap_start - seg_start;

            match seg {
                TimelineSegment::TrackBody {
                    samples,
                    src_start_frame,
                    ..
                } => {
                    let src_idx = (src_start_frame + seg_offset) * 2;
                    let src_end = (src_idx + count * 2).min(samples.len());
                    let copy_len = src_end.saturating_sub(src_idx);
                    out_stereo[out_offset..out_offset + copy_len]
                        .copy_from_slice(&samples[src_idx..src_end]);
                }
                TimelineSegment::Transition { samples, .. } => {
                    let src_idx = seg_offset * 2;
                    let src_end = (src_idx + count * 2).min(samples.len());
                    let copy_len = src_end.saturating_sub(src_idx);
                    out_stereo[out_offset..out_offset + copy_len]
                        .copy_from_slice(&samples[src_idx..src_end]);
                }
            }
        }
    }
}
