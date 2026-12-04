use std::f32::consts::FRAC_PI_2;

use crate::audio::TARGET_SAMPLE_RATE;
use crate::dsp::filters::{StereoBiquad, StereoDelay, ThreeBandSplitter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionStyle {
    EqualPower,
    BassSwap,
    FilterSweep,
    EchoOut,
    HardCut,
}

impl TransitionStyle {
    pub const ALL: [TransitionStyle; 5] = [
        TransitionStyle::EqualPower,
        TransitionStyle::BassSwap,
        TransitionStyle::FilterSweep,
        TransitionStyle::EchoOut,
        TransitionStyle::HardCut,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            TransitionStyle::EqualPower => "Equal-Power Crossfade",
            TransitionStyle::BassSwap => "Bass-Swap EQ",
            TransitionStyle::FilterSweep => "Filter Sweep",
            TransitionStyle::EchoOut => "Echo-Out Delay",
            TransitionStyle::HardCut => "Hard Cut / Slam",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            TransitionStyle::EqualPower => "Crossfade",
            TransitionStyle::BassSwap => "Bass-Swap",
            TransitionStyle::FilterSweep => "Filter Sweep",
            TransitionStyle::EchoOut => "Echo-Out",
            TransitionStyle::HardCut => "Hard Cut",
        }
    }
}

/// Render a transition between `outgoing` (Track A) and `incoming` (Track B).
/// Both slices are stereo interleaved f32 of length `num_frames * 2`.
pub fn render_transition(
    outgoing: &[f32],
    incoming: &[f32],
    num_frames: usize,
    style: TransitionStyle,
    outgoing_bpm: f32,
) -> Vec<f32> {
    let mut out = vec![0.0_f32; num_frames * 2];
    if num_frames == 0 {
        return out;
    }

    let sr = TARGET_SAMPLE_RATE as f32;

    match style {
        TransitionStyle::EqualPower => {
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let g_a = (t * FRAC_PI_2).cos();
                let g_b = (t * FRAC_PI_2).sin();
                out[f * 2] = (outgoing[f * 2] * g_a + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] =
                    (outgoing[f * 2 + 1] * g_a + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::BassSwap => {
            let mut split_a = ThreeBandSplitter::new(sr);
            let mut split_b = ThreeBandSplitter::new(sr);
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let (low_a, mid_a, high_a) = split_a.split(outgoing[f * 2], outgoing[f * 2 + 1]);
                let (low_b, mid_b, high_b) = split_b.split(incoming[f * 2], incoming[f * 2 + 1]);

                // Mids and Highs crossfade smoothly
                let g_mh_a = (t * FRAC_PI_2).cos();
                let g_mh_b = (t * FRAC_PI_2).sin();

                // Bass swaps cleanly around midpoint [0.45 .. 0.55]
                let bass_t = ((t - 0.45) / 0.10).clamp(0.0, 1.0);
                let g_low_a = 1.0 - bass_t;
                let g_low_b = bass_t;

                let l = low_a.0 * g_low_a
                    + low_b.0 * g_low_b
                    + (mid_a.0 + high_a.0) * g_mh_a
                    + (mid_b.0 + high_b.0) * g_mh_b;
                let r = low_a.1 * g_low_a
                    + low_b.1 * g_low_b
                    + (mid_a.1 + high_a.1) * g_mh_a
                    + (mid_b.1 + high_b.1) * g_mh_b;

                out[f * 2] = l.clamp(-1.0, 1.0);
                out[f * 2 + 1] = r.clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::FilterSweep => {
            let mut hp_a = StereoBiquad::identity();
            let mut lp_b = StereoBiquad::identity();
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                // Update filter cutoffs every 32 frames for efficiency
                if f % 32 == 0 {
                    // Track A: High-pass sweeps 20 Hz -> 2500 Hz
                    let hp_freq = 20.0 * (125.0_f32).powf(t);
                    hp_a.set_highpass(sr, hp_freq, 1.2);
                    // Track B: Low-pass sweeps 300 Hz -> 20000 Hz
                    let lp_freq = 300.0 * (66.6_f32).powf(t);
                    lp_b.set_lowpass(sr, lp_freq, 1.2);
                }

                let (al, ar) = hp_a.process(outgoing[f * 2], outgoing[f * 2 + 1]);
                let (bl, br) = lp_b.process(incoming[f * 2], incoming[f * 2 + 1]);

                let g_a = (t * FRAC_PI_2).cos();
                let g_b = (t * FRAC_PI_2).sin();

                out[f * 2] = (al * g_a + bl * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (ar * g_a + br * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::EchoOut => {
            // Dotted-eighth (0.75 beat) stereo delay
            let beat_frames = (60.0 / outgoing_bpm.max(60.0) * sr) as usize;
            let delay_frames = (beat_frames as f32 * 0.75) as usize;
            let mut delay = StereoDelay::new(delay_frames, 0.58);

            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                // Outgoing dry fades out in first 60% of transition, while feeding delay
                let dry_a = (1.0 - (t / 0.6).min(1.0)).powf(1.5);
                let send_a = if t < 0.65 { 0.65 } else { 0.0 };
                let (dl, dr) = delay.process(outgoing[f * 2], outgoing[f * 2 + 1], send_a);

                let g_b = (t * FRAC_PI_2).sin();
                let l = outgoing[f * 2] * dry_a + dl * 0.7 + incoming[f * 2] * g_b;
                let r = outgoing[f * 2 + 1] * dry_a + dr * 0.7 + incoming[f * 2 + 1] * g_b;

                out[f * 2] = l.clamp(-1.0, 1.0);
                out[f * 2 + 1] = r.clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::HardCut => {
            let mid = num_frames / 2;
            let micro_fade = (sr * 0.005) as usize; // 5 ms anti-click
            for f in 0..num_frames {
                if f + micro_fade < mid {
                    out[f * 2] = outgoing[f * 2];
                    out[f * 2 + 1] = outgoing[f * 2 + 1];
                } else if f >= mid + micro_fade {
                    out[f * 2] = incoming[f * 2];
                    out[f * 2 + 1] = incoming[f * 2 + 1];
                } else {
                    let t = (f - (mid - micro_fade)) as f32 / (2 * micro_fade).max(1) as f32;
                    out[f * 2] = outgoing[f * 2] * (1.0 - t) + incoming[f * 2] * t;
                    out[f * 2 + 1] = outgoing[f * 2 + 1] * (1.0 - t) + incoming[f * 2 + 1] * t;
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_transitions_finite_and_bounded() {
        let n = 44100;
        let a: Vec<f32> = (0..n * 2).map(|i| (i as f32 * 0.01).sin() * 0.8).collect();
        let b: Vec<f32> = (0..n * 2).map(|i| (i as f32 * 0.02).cos() * 0.8).collect();

        for style in TransitionStyle::ALL {
            let out = render_transition(&a, &b, n, style, 128.0);
            assert_eq!(out.len(), n * 2);
            assert!(
                out.iter().all(|s| s.is_finite() && s.abs() <= 1.0),
                "Transition {:?} produced invalid samples",
                style
            );
        }
    }
}
