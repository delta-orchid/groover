use super::TARGET_SAMPLE_RATE;

/// Analyze stereo PCM samples at TARGET_SAMPLE_RATE:
/// Returns (detected_bpm, beat_offset_frames, cue_in_frames, cue_out_frames, waveform_peaks).
pub fn analyze_track(samples: &[f32]) -> (f32, usize, usize, usize, Vec<(f32, f32)>) {
    let num_frames = samples.len() / 2;
    let (cue_in, cue_out) = detect_cue_points(samples, num_frames);
    let ((bpm, beat_offset), peaks) = rayon::join(
        || detect_bpm_and_offset(samples, num_frames),
        || compute_waveform_peaks(samples, num_frames, 1200),
    );
    (bpm, beat_offset, cue_in, cue_out, peaks)
}

/// Detect leading and trailing silence (< -50 dB) to trim dead air.
fn detect_cue_points(samples: &[f32], num_frames: usize) -> (usize, usize) {
    if num_frames == 0 {
        return (0, 0);
    }
    let threshold = 0.00316_f32; // ~ -50 dB
    let mut cue_in = 0;
    for f in 0..num_frames {
        let l = samples[f * 2].abs();
        let r = samples[f * 2 + 1].abs();
        if l > threshold || r > threshold {
            cue_in = f;
            break;
        }
    }

    let mut cue_out = num_frames;
    for f in (cue_in..num_frames).rev() {
        let l = samples[f * 2].abs();
        let r = samples[f * 2 + 1].abs();
        if l > threshold || r > threshold {
            cue_out = (f + 1).min(num_frames);
            break;
        }
    }

    // Ensure at least 1 frame if non-empty
    if cue_out <= cue_in {
        cue_in = 0;
        cue_out = num_frames;
    }
    (cue_in, cue_out)
}

/// Compute downsampled (min, max) peaks for fast egui waveform rendering.
pub fn compute_waveform_peaks(samples: &[f32], num_frames: usize, target_buckets: usize) -> Vec<(f32, f32)> {
    if num_frames == 0 || target_buckets == 0 {
        return Vec::new();
    }
    let buckets = target_buckets.min(num_frames);
    let frames_per_bucket = num_frames as f64 / buckets as f64;
    let mut peaks = Vec::with_capacity(buckets);

    for b in 0..buckets {
        let start = (b as f64 * frames_per_bucket) as usize;
        let end = (((b + 1) as f64 * frames_per_bucket) as usize).min(num_frames);
        let mut min_v = 0.0_f32;
        let mut max_v = 0.0_f32;
        for f in start..end {
            let mono = 0.5 * (samples[f * 2] + samples[f * 2 + 1]);
            if mono < min_v {
                min_v = mono;
            }
            if mono > max_v {
                max_v = mono;
            }
        }
        peaks.push((min_v, max_v));
    }
    peaks
}

/// Estimate BPM (60..180 BPM) and first beat offset using onset energy autocorrelation.
pub fn detect_bpm_and_offset(samples: &[f32], num_frames: usize) -> (f32, usize) {
    if num_frames < TARGET_SAMPLE_RATE as usize * 2 {
        return (120.0, 0);
    }

    // Analyze up to 60 seconds from the middle/start of the track for speed & accuracy
    let hop = 441; // 10 ms at 44100 Hz (100 Hz envelope rate)
    let env_rate = TARGET_SAMPLE_RATE as f64 / hop as f64; // 100.0 Hz
    let max_frames = (TARGET_SAMPLE_RATE as usize * 90).min(num_frames);
    let num_hops = max_frames / hop;
    if num_hops < 200 {
        return (120.0, 0);
    }

    // Compute RMS energy per 10ms frame, then half-wave rectified first-order difference (onset strength)
    let mut energy = Vec::with_capacity(num_hops);
    for h in 0..num_hops {
        let start = h * hop;
        let end = (start + hop).min(max_frames);
        let mut sum_sq = 0.0_f32;
        for f in start..end {
            let m = 0.5 * (samples[f * 2] + samples[f * 2 + 1]);
            sum_sq += m * m;
        }
        energy.push((sum_sq / (end - start) as f32).sqrt());
    }

    let mut onset = vec![0.0_f32; num_hops];
    for i in 1..num_hops {
        let diff = energy[i] - energy[i - 1];
        if diff > 0.0 {
            onset[i] = diff;
        }
    }

    // Autocorrelation over lag range corresponding to 60..180 BPM
    let min_bpm = 60.0_f64;
    let max_bpm = 180.0_f64;
    let min_lag = (60.0 * env_rate / max_bpm).round() as usize; // ~33
    let max_lag = (60.0 * env_rate / min_bpm).round() as usize; // ~100

    let mut best_lag = min_lag;
    let mut best_score = -1.0_f64;

    for lag in min_lag..=max_lag {
        if lag >= num_hops {
            break;
        }
        let count = num_hops - lag;
        let corr: f64 = onset[..count]
            .iter()
            .zip(onset[lag..lag + count].iter())
            .map(|(&a, &b)| (a as f64) * (b as f64))
            .sum::<f64>()
            / count as f64;

        // Perceptual tempo weighting centered around 120 BPM (reduces half/double-time errors)
        let bpm = 60.0 * env_rate / lag as f64;
        let weight = (-0.5 * ((bpm - 120.0) / 38.0).powi(2)).exp();
        let score = corr * (0.6 + 0.4 * weight);

        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }

    let detected_bpm = (60.0 * env_rate / best_lag as f64) as f32;
    let rounded_bpm = (detected_bpm * 2.0).round() / 2.0; // snap to 0.5 BPM

    // Estimate beat phase (offset within one beat period)
    let period_hops = best_lag;
    let mut best_phase = 0;
    let mut best_phase_score = -1.0_f64;
    for phase in 0..period_hops {
        let mut s = 0.0_f64;
        let mut idx = phase;
        while idx < num_hops {
            s += onset[idx] as f64;
            idx += period_hops;
        }
        if s > best_phase_score {
            best_phase_score = s;
            best_phase = phase;
        }
    }

    let beat_offset_frames = best_phase * hop;
    (rounded_bpm.clamp(60.0, 180.0), beat_offset_frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_click_track(bpm: f32, secs: usize) -> Vec<f32> {
        let total_frames = TARGET_SAMPLE_RATE as usize * secs;
        let mut samples = vec![0.0_f32; total_frames * 2];
        let beat_interval = (60.0 / bpm * TARGET_SAMPLE_RATE as f32) as usize;
        let mut pos = 0;
        while pos < total_frames {
            for k in 0..400 {
                if pos + k < total_frames {
                    let env = 1.0 - (k as f32 / 400.0);
                    let val = env * (k as f32 * 0.15).sin();
                    samples[(pos + k) * 2] = val;
                    samples[(pos + k) * 2 + 1] = val;
                }
            }
            pos += beat_interval;
        }
        samples
    }

    #[test]
    fn test_bpm_detection_128() {
        let samples = make_click_track(128.0, 12);
        let (bpm, _) = detect_bpm_and_offset(&samples, samples.len() / 2);
        assert!((bpm - 128.0).abs() <= 2.0, "Expected ~128 BPM, got {}", bpm);
    }

    #[test]
    fn test_bpm_detection_95() {
        let samples = make_click_track(95.0, 12);
        let (bpm, _) = detect_bpm_and_offset(&samples, samples.len() / 2);
        assert!((bpm - 95.0).abs() <= 2.0, "Expected ~95 BPM, got {}", bpm);
    }
}
