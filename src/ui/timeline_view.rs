use eframe::egui;

use crate::audio::TrackData;
use crate::dsp::transitions::TransitionStyle;
use crate::mix::timeline::{MixTimeline, TimelineSegment};

pub fn track_color(track_idx: usize) -> egui::Color32 {
    const TRACK_COLORS: [egui::Color32; 4] = [
        egui::Color32::from_rgb(66, 133, 244),
        egui::Color32::from_rgb(92, 107, 192),
        egui::Color32::from_rgb(38, 166, 154),
        egui::Color32::from_rgb(126, 87, 194),
    ];
    TRACK_COLORS[track_idx % TRACK_COLORS.len()]
}

fn transition_color(style: TransitionStyle) -> egui::Color32 {
    match style {
        TransitionStyle::EqualPower => egui::Color32::from_rgb(76, 175, 80),
        TransitionStyle::BassSwap => egui::Color32::from_rgb(255, 152, 0),
        TransitionStyle::FilterSweep => egui::Color32::from_rgb(156, 39, 176),
        TransitionStyle::EchoOut => egui::Color32::from_rgb(0, 188, 212),
        TransitionStyle::HardCut => egui::Color32::from_rgb(244, 67, 54),
        TransitionStyle::TapeStop => egui::Color32::from_rgb(233, 30, 99),
        TransitionStyle::Backspin => egui::Color32::from_rgb(255, 87, 34),
        TransitionStyle::ReverbWash => egui::Color32::from_rgb(33, 150, 243),
        TransitionStyle::LowPassOut => egui::Color32::from_rgb(63, 81, 181),
        TransitionStyle::HighPassIn => egui::Color32::from_rgb(0, 150, 136),
        TransitionStyle::BeatStutter => egui::Color32::from_rgb(255, 193, 7),
        TransitionStyle::ThreeBandCascade => egui::Color32::from_rgb(139, 195, 74),
        TransitionStyle::PhaserSweep => egui::Color32::from_rgb(171, 71, 188),
        TransitionStyle::LoFiCrush => egui::Color32::from_rgb(121, 85, 72),
        TransitionStyle::DropSilence => egui::Color32::from_rgb(158, 158, 158),
    }
}

/// Draw the interactive visual mix timeline with waveforms, transition zones, and scrubbable playhead.
/// Returns `Some(seek_frame)` if the user clicked or dragged on the timeline.
pub fn draw_timeline(
    ui: &mut egui::Ui,
    timeline: &MixTimeline,
    tracks: &[TrackData],
    playhead_frame: usize,
) -> Option<usize> {
    let desired_height = 110.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), desired_height),
        egui::Sense::click_and_drag(),
    );

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, egui::Color32::from_rgb(22, 24, 30));
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 54, 66)),
    );

    if timeline.total_frames == 0 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop MP3 or WAV files anywhere to build your mix",
            egui::FontId::proportional(14.0),
            egui::Color32::from_rgb(130, 136, 150),
        );
        return None;
    }

    let total_f = timeline.total_frames as f32;

    for seg in &timeline.segments {
        let x0 = rect.left() + (seg.start_frame() as f32 / total_f) * rect.width();
        let x1 = rect.left() + (seg.end_frame() as f32 / total_f) * rect.width();
        let seg_rect = egui::Rect::from_min_max(
            egui::pos2(x0, rect.top() + 4.0),
            egui::pos2(x1.max(x0 + 1.0), rect.bottom() - 4.0),
        );

        match seg {
            TimelineSegment::TrackBody {
                track_idx,
                track_name,
                ..
            } => {
                let base_col = track_color(*track_idx);
                let bg_col = base_col.linear_multiply(0.22);
                painter.rect_filled(seg_rect, 3.0, bg_col);

                // Draw waveform peaks if available
                if let Some(track) = tracks.get(*track_idx) {
                    if !track.waveform_peaks.is_empty() {
                        let mid_y = seg_rect.center().y;
                        let half_h = seg_rect.height() * 0.38;
                        let w = seg_rect.width().max(1.0);
                        let num_bars = (w as usize).clamp(1, 300);
                        let peaks = &track.waveform_peaks;
                        let stroke = egui::Stroke::new(1.0_f32, base_col.linear_multiply(0.85));
                        let mut shapes = Vec::with_capacity(num_bars);
                        for b in 0..num_bars {
                            let p_idx = (b * peaks.len()) / num_bars;
                            let (min_v, max_v) = peaks[p_idx];
                            let bx = seg_rect.left() + (b as f32 / num_bars as f32) * w;
                            let y_top = mid_y - max_v.abs().min(1.0) * half_h;
                            let y_bot = mid_y + min_v.abs().min(1.0) * half_h;
                            shapes.push(egui::Shape::line_segment(
                                [egui::pos2(bx, y_top), egui::pos2(bx, y_bot)],
                                stroke,
                            ));
                        }
                        painter.extend(shapes);
                    }
                }

                if seg_rect.width() > 45.0 {
                    painter.text(
                        egui::pos2(seg_rect.left() + 6.0, seg_rect.top() + 4.0),
                        egui::Align2::LEFT_TOP,
                        track_name,
                        egui::FontId::proportional(11.0),
                        egui::Color32::from_rgb(220, 225, 235),
                    );
                }
            }
            TimelineSegment::Transition { style, beats, .. } => {
                let col = transition_color(*style);
                painter.rect_filled(seg_rect, 2.0, col.linear_multiply(0.35));
                painter.rect_stroke(seg_rect, 2.0, egui::Stroke::new(1.0_f32, col));
                if seg_rect.width() > 36.0 {
                    painter.text(
                        seg_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("{}\n{}b", style.short_label(), beats),
                        egui::FontId::proportional(10.0),
                        egui::Color32::WHITE,
                    );
                }
            }
        }
    }

    // Playhead
    let px = rect.left() + (playhead_frame as f32 / total_f).clamp(0.0, 1.0) * rect.width();
    painter.line_segment(
        [egui::pos2(px, rect.top()), egui::pos2(px, rect.bottom())],
        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(255, 82, 82)),
    );

    if (response.clicked() || response.dragged()) && response.interact_pointer_pos().is_some() {
        let pos = response.interact_pointer_pos().unwrap();
        let norm = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        return Some((norm * total_f) as usize);
    }

    None
}
