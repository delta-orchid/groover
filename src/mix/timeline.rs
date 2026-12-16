use std::collections::{HashMap, HashSet};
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
}

impl MixingMode {
    pub const ALL: [MixingMode; 6] = [
        MixingMode::Manual,
        MixingMode::FilenameAsc,
        MixingMode::FilenameDesc,
        MixingMode::BpmAsc,
        MixingMode::BpmDesc,
        MixingMode::BpmSmooth,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            MixingMode::Manual => "Manual Order",
            MixingMode::FilenameAsc => "Filename (A-Z)",
            MixingMode::FilenameDesc => "Filename (Z-A)",
            MixingMode::BpmAsc => "BPM (Low -> High)",
            MixingMode::BpmDesc => "BPM (High -> Low)",
            MixingMode::BpmSmooth => "BPM (Smooth Nearest)",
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

pub const BEAT_OPTIONS: [u32; 4] = [4, 8, 16, 32];

#[derive(Clone, Debug)]
pub struct TransitionShuffleConfig {
    pub shuffle_style: bool,
    pub shuffle_beats: bool,
    pub allowed_styles: Vec<TransitionStyle>,
    pub allowed_beats: Vec<u32>,
    /// Track IDs excluded from transition/beat shuffling (all tracks are included by default).
    pub excluded_track_ids: HashSet<u64>,
}

impl Default for TransitionShuffleConfig {
    fn default() -> Self {
        Self {
            shuffle_style: false,
            shuffle_beats: false,
            allowed_styles: TransitionStyle::ALL.to_vec(),
            allowed_beats: BEAT_OPTIONS.to_vec(),
            excluded_track_ids: HashSet::new(),
        }
    }
}

#[derive(Clone)]
pub struct MixPlan {
    pub tracks: Vec<TrackData>,
    pub mode: MixingMode,
    pub default_transition: TransitionConfig,
    /// Per-pair overrides keyed by (outgoing_track_id, incoming_track_id)
    pub overrides: HashMap<(u64, u64), TransitionConfig>,
    pub shuffle_config: TransitionShuffleConfig,
}

impl MixPlan {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            mode: MixingMode::BpmSmooth,
            default_transition: TransitionConfig::default(),
            overrides: HashMap::new(),
            shuffle_config: TransitionShuffleConfig::default(),
        }
    }

    pub fn transition_for(&self, out_id: u64, in_id: u64) -> TransitionConfig {
        self.overrides
            .get(&(out_id, in_id))
            .copied()
            .unwrap_or(self.default_transition)
    }

    pub fn is_track_shuffled(&self, track_id: u64) -> bool {
        !self.shuffle_config.excluded_track_ids.contains(&track_id)
    }

    pub fn is_shuffle_active(&self) -> bool {
        self.shuffle_config.shuffle_style || self.shuffle_config.shuffle_beats
    }

    fn pick_random_style(&self, rng: &mut impl rand::Rng) -> TransitionStyle {
        self.shuffle_config
            .allowed_styles
            .choose(rng)
            .copied()
            .unwrap_or(self.default_transition.style)
    }

    fn pick_random_beats(&self, rng: &mut impl rand::Rng) -> u32 {
        self.shuffle_config
            .allowed_beats
            .choose(rng)
            .copied()
            .unwrap_or(self.default_transition.beats)
    }

    fn shuffle_pairs(&mut self, overwrite_existing: bool) {
        if !self.is_shuffle_active() || self.tracks.len() < 2 {
            return;
        }
        let mut rng = thread_rng();
        let pairs: Vec<(u64, u64)> = self
            .tracks
            .windows(2)
            .map(|w| (w[0].id, w[1].id))
            .collect();

        for key in pairs {
            if !self.is_track_shuffled(key.0) {
                continue;
            }
            if !overwrite_existing && self.overrides.contains_key(&key) {
                continue;
            }
            let style = if self.shuffle_config.shuffle_style {
                self.pick_random_style(&mut rng)
            } else {
                self.default_transition.style
            };
            let beats = if self.shuffle_config.shuffle_beats {
                self.pick_random_beats(&mut rng)
            } else {
                self.default_transition.beats
            };
            self.overrides.insert(key, TransitionConfig { style, beats });
        }
    }

    /// Assign random transition styles and/or beat counts for all eligible adjacent track pairs.
    pub fn apply_transition_shuffle(&mut self) {
        self.shuffle_pairs(true);
    }

    /// Assign random transition styles and/or beat counts only for eligible pairs without an override yet.
    pub fn shuffle_missing_pairs(&mut self) {
        self.shuffle_pairs(false);
    }

    /// Clear or reset overrides on shuffled tracks when a shuffle toggle is turned off.
    pub fn handle_shuffle_toggle_off(&mut self, turned_off_style: bool, turned_off_beats: bool) {
        if !self.is_shuffle_active() {
            self.overrides
                .retain(|(out_id, _), _| self.shuffle_config.excluded_track_ids.contains(out_id));
            return;
        }
        let def_style = self.default_transition.style;
        let def_beats = self.default_transition.beats;
        let excluded = &self.shuffle_config.excluded_track_ids;
        for ((out_id, _), cfg) in self.overrides.iter_mut() {
            if excluded.contains(out_id) {
                continue;
            }
            if turned_off_style {
                cfg.style = def_style;
            }
            if turned_off_beats {
                cfg.beats = def_beats;
            }
        }
    }

    /// Keep the non-shuffled dimension on shuffled pairs in sync with `default_transition`.
    pub fn sync_unshuffled_default_field(&mut self) {
        if !self.is_shuffle_active() {
            return;
        }
        let def_style = self.default_transition.style;
        let def_beats = self.default_transition.beats;
        let shuffle_style = self.shuffle_config.shuffle_style;
        let shuffle_beats = self.shuffle_config.shuffle_beats;
        let excluded = &self.shuffle_config.excluded_track_ids;
        for ((out_id, _), cfg) in self.overrides.iter_mut() {
            if excluded.contains(out_id) {
                continue;
            }
            if !shuffle_style {
                cfg.style = def_style;
            }
            if !shuffle_beats {
                cfg.beats = def_beats;
            }
        }
    }

    /// Re-roll any shuffled pair whose style or beats is no longer in the allowed pool.
    pub fn sanitize_shuffled_overrides(&mut self) {
        if !self.is_shuffle_active() {
            return;
        }
        let mut rng = thread_rng();
        let keys: Vec<(u64, u64)> = self
            .tracks
            .windows(2)
            .map(|w| (w[0].id, w[1].id))
            .collect();
        for key in keys {
            if !self.is_track_shuffled(key.0) {
                continue;
            }
            let Some(mut cfg) = self.overrides.get(&key).copied() else {
                continue;
            };
            let mut changed = false;
            if self.shuffle_config.shuffle_style
                && !self.shuffle_config.allowed_styles.contains(&cfg.style)
            {
                cfg.style = self.pick_random_style(&mut rng);
                changed = true;
            }
            if self.shuffle_config.shuffle_beats
                && !self.shuffle_config.allowed_beats.contains(&cfg.beats)
            {
                cfg.beats = self.pick_random_beats(&mut rng);
                changed = true;
            }
            if changed {
                self.overrides.insert(key, cfg);
            }
        }
    }

    pub fn apply_mixing_mode(&mut self) {
        match self.mode {
            MixingMode::Manual => {}
            MixingMode::FilenameAsc => {
                self.tracks.sort_by_key(|a| a.name.to_lowercase());
            }
            MixingMode::FilenameDesc => {
                self.tracks
                    .sort_by_key(|a| std::cmp::Reverse(a.name.to_lowercase()));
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
        }
        self.shuffle_missing_pairs();
    }

    pub fn shuffle_tracks(&mut self) {
        let mut rng = thread_rng();
        self.tracks.shuffle(&mut rng);
        self.mode = MixingMode::Manual;
        self.shuffle_missing_pairs();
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
    #[allow(dead_code)]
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

                    let (stretched_a, stretched_b) = rayon::join(
                        || time_stretch_ramp(raw_a, 1.0, ratio_a_end, trans_frames),
                        || time_stretch_ramp(raw_b, ratio_b_start, 1.0, trans_frames),
                    );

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dummy_track(id: u64) -> TrackData {
        TrackData {
            id,
            path: PathBuf::from(format!("track_{}.mp3", id)),
            name: format!("Track {}", id),
            samples: Arc::new(Vec::new()),
            num_frames: 0,
            duration_secs: 60.0,
            bpm: 128.0,
            detected_bpm: 128.0,
            beat_offset_frames: 0,
            cue_in_frames: 0,
            cue_out_frames: 0,
            waveform_peaks: Vec::new(),
        }
    }

    #[test]
    fn test_apply_transition_shuffle_respects_pools_and_exclusions() {
        let mut plan = MixPlan::new();
        plan.tracks = vec![dummy_track(1), dummy_track(2), dummy_track(3)];
        plan.default_transition = TransitionConfig {
            style: TransitionStyle::HardCut,
            beats: 32,
        };
        plan.shuffle_config.shuffle_style = true;
        plan.shuffle_config.shuffle_beats = false;
        plan.shuffle_config.allowed_styles =
            vec![TransitionStyle::EqualPower, TransitionStyle::EchoOut];
        plan.shuffle_config.excluded_track_ids.insert(2);

        plan.apply_transition_shuffle();

        let pair_1_2 = plan.overrides.get(&(1, 2)).expect("track 1->2 should be shuffled");
        assert!(plan.shuffle_config.allowed_styles.contains(&pair_1_2.style));
        assert_eq!(pair_1_2.beats, 32);
        assert!(!plan.overrides.contains_key(&(2, 3)), "excluded track 2 should not be shuffled");
    }

    #[test]
    fn test_handle_shuffle_toggle_off_clears_or_resets() {
        let mut plan = MixPlan::new();
        plan.tracks = vec![dummy_track(1), dummy_track(2), dummy_track(3)];
        plan.default_transition = TransitionConfig {
            style: TransitionStyle::BassSwap,
            beats: 16,
        };
        plan.shuffle_config.excluded_track_ids.insert(2);
        // Manual override on excluded track 2
        plan.overrides.insert(
            (2, 3),
            TransitionConfig {
                style: TransitionStyle::HardCut,
                beats: 4,
            },
        );
        plan.shuffle_config.shuffle_style = true;
        plan.shuffle_config.shuffle_beats = true;
        plan.shuffle_config.allowed_styles = vec![TransitionStyle::FilterSweep];
        plan.shuffle_config.allowed_beats = vec![8];
        plan.apply_transition_shuffle();

        assert_eq!(plan.overrides.get(&(1, 2)).unwrap().style, TransitionStyle::FilterSweep);
        assert_eq!(plan.overrides.get(&(1, 2)).unwrap().beats, 8);

        // Turn off style shuffle only -> style resets to default, beats stays shuffled
        plan.shuffle_config.shuffle_style = false;
        plan.handle_shuffle_toggle_off(true, false);
        assert_eq!(plan.overrides.get(&(1, 2)).unwrap().style, TransitionStyle::BassSwap);
        assert_eq!(plan.overrides.get(&(1, 2)).unwrap().beats, 8);

        // Turn off beats shuffle too -> override on shuffled track 1 is cleared, excluded track 2 stays
        plan.shuffle_config.shuffle_beats = false;
        plan.handle_shuffle_toggle_off(false, true);
        assert!(!plan.overrides.contains_key(&(1, 2)));
        assert_eq!(plan.overrides.get(&(2, 3)).unwrap().style, TransitionStyle::HardCut);
    }

    #[test]
    fn test_sanitize_shuffled_overrides_replaces_disallowed_values() {
        let mut plan = MixPlan::new();
        plan.tracks = vec![dummy_track(1), dummy_track(2)];
        plan.shuffle_config.shuffle_style = true;
        plan.shuffle_config.shuffle_beats = true;
        plan.overrides.insert(
            (1, 2),
            TransitionConfig {
                style: TransitionStyle::HardCut,
                beats: 32,
            },
        );
        plan.shuffle_config.allowed_styles = vec![TransitionStyle::EqualPower];
        plan.shuffle_config.allowed_beats = vec![4];

        plan.sanitize_shuffled_overrides();

        let cfg = plan.overrides.get(&(1, 2)).unwrap();
        assert_eq!(cfg.style, TransitionStyle::EqualPower);
        assert_eq!(cfg.beats, 4);
    }
}
