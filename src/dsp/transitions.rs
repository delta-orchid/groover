use std::f32::consts::FRAC_PI_2;

use crate::audio::TARGET_SAMPLE_RATE;
use crate::dsp::filters::{
    StereoBiquad, StereoDelay, StereoPhaser, StereoReverb, ThreeBandSplitter,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionStyle {
    EqualPower,
    BassSwap,
    FilterSweep,
    EchoOut,
    HardCut,
    TapeStop,
    Backspin,
    ReverbWash,
    LowPassOut,
    HighPassIn,
    BeatStutter,
    ThreeBandCascade,
    PhaserSweep,
    LoFiCrush,
    DropSilence,
}

impl TransitionStyle {
    pub const ALL: [TransitionStyle; 15] = [
        TransitionStyle::EqualPower,
        TransitionStyle::BassSwap,
        TransitionStyle::FilterSweep,
        TransitionStyle::EchoOut,
        TransitionStyle::HardCut,
        TransitionStyle::TapeStop,
        TransitionStyle::Backspin,
        TransitionStyle::ReverbWash,
        TransitionStyle::LowPassOut,
        TransitionStyle::HighPassIn,
        TransitionStyle::BeatStutter,
        TransitionStyle::ThreeBandCascade,
        TransitionStyle::PhaserSweep,
        TransitionStyle::LoFiCrush,
        TransitionStyle::DropSilence,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            TransitionStyle::EqualPower => "Equal-Power Crossfade",
            TransitionStyle::BassSwap => "Bass-Swap EQ",
            TransitionStyle::FilterSweep => "Filter Sweep",
            TransitionStyle::EchoOut => "Echo-Out Delay",
            TransitionStyle::HardCut => "Hard Cut / Slam",
            TransitionStyle::TapeStop => "Tape Stop",
            TransitionStyle::Backspin => "Backspin",
            TransitionStyle::ReverbWash => "Reverb Wash",
            TransitionStyle::LowPassOut => "Low-Pass Out",
            TransitionStyle::HighPassIn => "High-Pass In",
            TransitionStyle::BeatStutter => "Beat Stutter",
            TransitionStyle::ThreeBandCascade => "3-Band Cascade",
            TransitionStyle::PhaserSweep => "Phaser Sweep",
            TransitionStyle::LoFiCrush => "Lo-Fi Crush",
            TransitionStyle::DropSilence => "Drop Silence",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            TransitionStyle::EqualPower => "Crossfade",
            TransitionStyle::BassSwap => "Bass-Swap",
            TransitionStyle::FilterSweep => "Filter Sweep",
            TransitionStyle::EchoOut => "Echo-Out",
            TransitionStyle::HardCut => "Hard Cut",
            TransitionStyle::TapeStop => "Tape Stop",
            TransitionStyle::Backspin => "Backspin",
            TransitionStyle::ReverbWash => "Reverb Wash",
            TransitionStyle::LowPassOut => "LP Out",
            TransitionStyle::HighPassIn => "HP In",
            TransitionStyle::BeatStutter => "Stutter",
            TransitionStyle::ThreeBandCascade => "3-Band",
            TransitionStyle::PhaserSweep => "Phaser",
            TransitionStyle::LoFiCrush => "Lo-Fi",
            TransitionStyle::DropSilence => "Drop Cut",
        }
    }
}

#[inline]
fn sample_lerp(buf: &[f32], pos: f32, num_frames: usize) -> (f32, f32) {
    if num_frames == 0 || pos < 0.0 || pos >= (num_frames - 1) as f32 {
        return (0.0, 0.0);
    }
    let i0 = pos.floor() as usize;
    let i1 = (i0 + 1).min(num_frames - 1);
    let frac = pos - i0 as f32;
    let l = buf[i0 * 2] * (1.0 - frac) + buf[i1 * 2] * frac;
    let r = buf[i0 * 2 + 1] * (1.0 - frac) + buf[i1 * 2 + 1] * frac;
    (l, r)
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
            let fade_start = mid.saturating_sub(micro_fade);
            for f in 0..num_frames {
                if f < fade_start {
                    out[f * 2] = outgoing[f * 2];
                    out[f * 2 + 1] = outgoing[f * 2 + 1];
                } else if f >= mid + micro_fade {
                    out[f * 2] = incoming[f * 2];
                    out[f * 2 + 1] = incoming[f * 2 + 1];
                } else {
                    let denom = (mid + micro_fade - fade_start).max(1) as f32;
                    let t = (f - fade_start) as f32 / denom;
                    out[f * 2] = outgoing[f * 2] * (1.0 - t) + incoming[f * 2] * t;
                    out[f * 2 + 1] = outgoing[f * 2 + 1] * (1.0 - t) + incoming[f * 2 + 1] * t;
                }
            }
        }
        TransitionStyle::TapeStop => {
            let mut pos = 0.0_f32;
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let (al, ar) = if t < 0.65 {
                    let t_stop = (t / 0.65).clamp(0.0, 1.0);
                    let speed = (1.0 - t_stop).powi(2);
                    let (sl, sr_s) = sample_lerp(outgoing, pos, num_frames);
                    pos += speed;
                    let fade = (1.0 - t_stop).powf(0.5);
                    (sl * fade, sr_s * fade)
                } else {
                    (0.0, 0.0)
                };

                let t_in = ((t - 0.50) / 0.50).clamp(0.0, 1.0);
                let g_b = (t_in * FRAC_PI_2).sin();
                out[f * 2] = (al + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (ar + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::Backspin => {
            let mut pos = 0.0_f32;
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let (al, ar) = if t < 0.15 {
                    let (sl, sr_s) = sample_lerp(outgoing, pos, num_frames);
                    pos += 1.0;
                    (sl, sr_s)
                } else if t < 0.70 {
                    let u = ((t - 0.15) / 0.55).clamp(0.0, 1.0);
                    // Spin backward fast then decelerate to a stop
                    let speed = -2.5 * (1.0 - u).powf(1.2);
                    let (sl, sr_s) = sample_lerp(outgoing, pos, num_frames);
                    pos = (pos + speed).max(0.0);
                    let fade = (1.0 - u).powf(0.6);
                    (sl * fade, sr_s * fade)
                } else {
                    (0.0, 0.0)
                };

                let t_in = ((t - 0.55) / 0.45).clamp(0.0, 1.0);
                let g_b = (t_in * FRAC_PI_2).sin();
                out[f * 2] = (al + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (ar + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::ReverbWash => {
            let mut reverb = StereoReverb::new(sr);
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let dry_a = (1.0 - t).powf(1.5);
                let send_a = if t < 0.75 { 1.0 - t * 0.5 } else { 0.0 };
                let (rl, rr) = reverb.process(outgoing[f * 2] * send_a, outgoing[f * 2 + 1] * send_a);
                let wet_gain = (t * std::f32::consts::PI).sin() * 0.75;
                let g_b = (t * FRAC_PI_2).sin();

                out[f * 2] = (outgoing[f * 2] * dry_a + rl * wet_gain + incoming[f * 2] * g_b)
                    .clamp(-1.0, 1.0);
                out[f * 2 + 1] =
                    (outgoing[f * 2 + 1] * dry_a + rr * wet_gain + incoming[f * 2 + 1] * g_b)
                        .clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::LowPassOut => {
            let mut lp_a = StereoBiquad::identity();
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                if f % 32 == 0 {
                    let lp_freq = 18000.0 * (80.0_f32 / 18000.0).powf(t);
                    lp_a.set_lowpass(sr, lp_freq, 1.0);
                }
                let (al, ar) = lp_a.process(outgoing[f * 2], outgoing[f * 2 + 1]);
                let g_a = (t * FRAC_PI_2).cos();
                let g_b = (t * FRAC_PI_2).sin();
                out[f * 2] = (al * g_a + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (ar * g_a + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::HighPassIn => {
            let mut hp_b = StereoBiquad::identity();
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                if f % 32 == 0 {
                    let hp_freq = 4000.0 * (20.0_f32 / 4000.0).powf(t);
                    hp_b.set_highpass(sr, hp_freq, 1.0);
                }
                let (bl, br) = hp_b.process(incoming[f * 2], incoming[f * 2 + 1]);
                let g_a = (t * FRAC_PI_2).cos();
                let g_b = (t * FRAC_PI_2).sin();
                out[f * 2] = (outgoing[f * 2] * g_a + bl * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (outgoing[f * 2 + 1] * g_a + br * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::BeatStutter => {
            let beat_frames = 60.0 / outgoing_bpm.max(60.0) * sr;
            let step_frames = (beat_frames * 0.25).max(64.0); // 16th-note stutter
            let ramp = (sr * 0.005).max(1.0);
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let phase = (f as f32 % step_frames) / step_frames;
                let duty = 0.85 - 0.60 * t;
                let gate = if phase < duty {
                    let edge_in = (phase * step_frames / ramp).min(1.0);
                    let edge_out = ((duty - phase) * step_frames / ramp).min(1.0);
                    edge_in.min(edge_out)
                } else {
                    0.0
                };
                let g_a = (t * FRAC_PI_2).cos() * gate;
                let g_b = (t * FRAC_PI_2).sin();
                out[f * 2] = (outgoing[f * 2] * g_a + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] =
                    (outgoing[f * 2 + 1] * g_a + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::ThreeBandCascade => {
            let mut split_a = ThreeBandSplitter::new(sr);
            let mut split_b = ThreeBandSplitter::new(sr);
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let (low_a, mid_a, high_a) = split_a.split(outgoing[f * 2], outgoing[f * 2 + 1]);
                let (low_b, mid_b, high_b) = split_b.split(incoming[f * 2], incoming[f * 2 + 1]);

                let t_high = (t / 0.40).clamp(0.0, 1.0);
                let t_mid = ((t - 0.30) / 0.40).clamp(0.0, 1.0);
                let t_low = ((t - 0.60) / 0.40).clamp(0.0, 1.0);

                let g_ha = (t_high * FRAC_PI_2).cos();
                let g_hb = (t_high * FRAC_PI_2).sin();
                let g_ma = (t_mid * FRAC_PI_2).cos();
                let g_mb = (t_mid * FRAC_PI_2).sin();
                let g_la = (t_low * FRAC_PI_2).cos();
                let g_lb = (t_low * FRAC_PI_2).sin();

                let l = low_a.0 * g_la
                    + low_b.0 * g_lb
                    + mid_a.0 * g_ma
                    + mid_b.0 * g_mb
                    + high_a.0 * g_ha
                    + high_b.0 * g_hb;
                let r = low_a.1 * g_la
                    + low_b.1 * g_lb
                    + mid_a.1 * g_ma
                    + mid_b.1 * g_mb
                    + high_a.1 * g_ha
                    + high_b.1 * g_hb;

                out[f * 2] = l.clamp(-1.0, 1.0);
                out[f * 2 + 1] = r.clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::PhaserSweep => {
            let mut phaser = StereoPhaser::new(0.65);
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                if f % 32 == 0 {
                    let freq = 250.0 * (14.0_f32).powf(t);
                    phaser.set_freq(sr, freq);
                }
                let (pl, pr) = phaser.process(outgoing[f * 2], outgoing[f * 2 + 1]);
                let g_a = (t * FRAC_PI_2).cos();
                let g_b = (t * FRAC_PI_2).sin();
                out[f * 2] = (pl * g_a + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (pr * g_a + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::LoFiCrush => {
            let mut held_l = 0.0_f32;
            let mut held_r = 0.0_f32;
            let mut hold_counter = 0usize;
            for f in 0..num_frames {
                let t = f as f32 / num_frames.max(1) as f32;
                let hold_len = 1 + (23.0 * t * t) as usize;
                if hold_counter == 0 {
                    let levels = (32768.0_f32 * (1.0 - t * 0.9998)).max(6.0);
                    held_l = (outgoing[f * 2] * levels).round() / levels;
                    held_r = (outgoing[f * 2 + 1] * levels).round() / levels;
                }
                hold_counter = (hold_counter + 1) % hold_len;

                let g_a = (t * FRAC_PI_2).cos();
                let g_b = (t * FRAC_PI_2).sin();
                out[f * 2] = (held_l * g_a + incoming[f * 2] * g_b).clamp(-1.0, 1.0);
                out[f * 2 + 1] = (held_r * g_a + incoming[f * 2 + 1] * g_b).clamp(-1.0, 1.0);
            }
        }
        TransitionStyle::DropSilence => {
            let cut_out = (num_frames as f32 * 0.42) as usize;
            let cut_in = (num_frames as f32 * 0.54) as usize;
            let micro_fade = ((sr * 0.005) as usize).max(1);
            for f in 0..num_frames {
                if f < cut_out {
                    let fade = if f + micro_fade >= cut_out {
                        (cut_out - f) as f32 / micro_fade as f32
                    } else {
                        1.0
                    };
                    out[f * 2] = (outgoing[f * 2] * fade).clamp(-1.0, 1.0);
                    out[f * 2 + 1] = (outgoing[f * 2 + 1] * fade).clamp(-1.0, 1.0);
                } else if f < cut_in {
                    out[f * 2] = 0.0;
                    out[f * 2 + 1] = 0.0;
                } else {
                    let fade = ((f - cut_in) as f32 / micro_fade as f32).min(1.0);
                    out[f * 2] = (incoming[f * 2] * fade).clamp(-1.0, 1.0);
                    out[f * 2 + 1] = (incoming[f * 2 + 1] * fade).clamp(-1.0, 1.0);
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

    #[test]
    fn test_short_transitions_and_drop_silence() {
        let n = 128;
        let a = vec![0.5_f32; n * 2];
        let b = vec![-0.5_f32; n * 2];
        for style in TransitionStyle::ALL {
            let out = render_transition(&a, &b, n, style, 120.0);
            assert_eq!(out.len(), n * 2);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        }

        let drop_n = 1000;
        let a_long = vec![0.6_f32; drop_n * 2];
        let b_long = vec![0.6_f32; drop_n * 2];
        let drop_out = render_transition(&a_long, &b_long, drop_n, TransitionStyle::DropSilence, 128.0);
        // Middle silent gap [420..540) should be zero
        assert!(drop_out[450 * 2..510 * 2].iter().all(|&s| s == 0.0));
    }
}
