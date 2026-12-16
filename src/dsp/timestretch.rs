use std::f32::consts::PI;

/// Pitch-preserving WSOLA (Waveform Similarity Overlap-Add) time-stretcher.
/// Given a stereo input slice `input` and a tempo ratio function `ratio(t)` (where `t` in `0.0..=1.0`),
/// produces `target_out_frames` stereo frames without changing pitch.
///
/// `ratio > 1.0` means faster playback (shorter output); `ratio < 1.0` means slower playback.
pub fn time_stretch_ramp(
    input: &[f32],
    start_ratio: f32,
    end_ratio: f32,
    target_out_frames: usize,
) -> Vec<f32> {
    let in_frames = input.len() / 2;
    if in_frames == 0 || target_out_frames == 0 {
        return vec![0.0_f32; target_out_frames * 2];
    }

    // Fast path: if tempo difference is negligible, just copy/pad
    if (start_ratio - 1.0).abs() < 0.005 && (end_ratio - 1.0).abs() < 0.005 {
        let mut out = vec![0.0_f32; target_out_frames * 2];
        let copy_frames = in_frames.min(target_out_frames);
        out[..copy_frames * 2].copy_from_slice(&input[..copy_frames * 2]);
        return out;
    }

    let win_size: usize = 2048; // ~46 ms at 44.1 kHz
    let hop_out: usize = win_size / 4; // 75% overlap
    let search_radius: usize = 256; // ~5.8 ms similarity search

    // Precompute Hann window
    let hann: Vec<f32> = (0..win_size)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / win_size as f32).cos()))
        .collect();

    let mut out = vec![0.0_f32; (target_out_frames + win_size) * 2];
    let mut norm = vec![0.0_f32; target_out_frames + win_size];

    let mut out_pos: usize = 0;
    let mut in_pos_f: f64 = 0.0;

    while out_pos < target_out_frames {
        let t = (out_pos as f32 / target_out_frames.max(1) as f32).clamp(0.0, 1.0);
        let ratio = start_ratio + (end_ratio - start_ratio) * t;

        let nominal_in = in_pos_f.round() as isize;
        let mut best_in = nominal_in.clamp(0, (in_frames.saturating_sub(win_size)) as isize) as usize;

        // WSOLA similarity search against already-synthesized overlap region
        if out_pos > 0 && in_frames > win_size + search_radius {
            let min_cand = (nominal_in - search_radius as isize).max(0) as usize;
            let max_cand = (nominal_in + search_radius as isize)
                .min((in_frames - win_size) as isize) as usize;

            let mut best_corr = f32::NEG_INFINITY;
            let cmp_len = hop_out.min(256);
            let out_ref = &out[out_pos * 2..(out_pos + cmp_len) * 2];

            // Step by 4 frames for fast similarity search
            let mut cand = min_cand;
            while cand <= max_cand {
                let in_slice = &input[cand * 2..(cand + cmp_len) * 2];
                let corr: f32 = out_ref
                    .iter()
                    .zip(in_slice.iter())
                    .map(|(&o, &i)| o * i)
                    .sum();
                if corr > best_corr {
                    best_corr = corr;
                    best_in = cand;
                }
                cand += 4;
            }
        }

        // Overlap-add Hann-windowed grain
        for k in 0..win_size {
            if best_in + k >= in_frames {
                break;
            }
            let w = hann[k];
            let o_idx = (out_pos + k) * 2;
            let i_idx = (best_in + k) * 2;
            out[o_idx] += input[i_idx] * w;
            out[o_idx + 1] += input[i_idx + 1] * w;
            norm[out_pos + k] += w;
        }

        out_pos += hop_out;
        in_pos_f += hop_out as f64 * ratio as f64;
    }

    // Normalize by accumulated window weights in-place
    for f in 0..target_out_frames {
        let n = norm[f];
        if n > 1e-5 {
            let inv = 1.0 / n;
            out[f * 2] = (out[f * 2] * inv).clamp(-1.0, 1.0);
            out[f * 2 + 1] = (out[f * 2 + 1] * inv).clamp(-1.0, 1.0);
        } else {
            out[f * 2] = 0.0;
            out[f * 2 + 1] = 0.0;
        }
    }
    out.truncate(target_out_frames * 2);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wsola_length_and_finiteness() {
        let in_frames = 44100 * 2;
        let input: Vec<f32> = (0..in_frames * 2)
            .map(|i| ((i as f32) * 0.02).sin() * 0.5)
            .collect();
        let target = 44100;
        let out = time_stretch_ramp(&input, 1.0, 1.1, target);
        assert_eq!(out.len(), target * 2);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }
}
