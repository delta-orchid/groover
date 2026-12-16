use eframe::egui;

use crate::dsp::transitions::TransitionStyle;
use crate::mix::timeline::{MixPlan, MixingMode, BEAT_OPTIONS};

pub enum TrackListAction {
    None,
    RebuildTimeline,
}

fn format_duration(secs: f64) -> String {
    let total = secs.round() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{:02}:{:02}", m, s)
}

pub fn draw_track_list(ui: &mut egui::Ui, plan: &mut MixPlan) -> TrackListAction {
    let mut action = TrackListAction::None;

    if plan.tracks.is_empty() {
        return action;
    }

    let mut swap_pair: Option<(usize, usize)> = None;
    let mut remove_idx: Option<usize> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let count = plan.tracks.len();
            for i in 0..count {
                let track_id = plan.tracks[i].id;
                let track_name = plan.tracks[i].name.clone();
                let duration = plan.tracks[i].duration_secs;

                egui::Frame::group(ui.style())
                    .fill(super::timeline_view::track_color(i))
                    .rounding(6.0)
                    .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{:02}", i + 1))
                                    .monospace()
                                    .strong()
                                    .color(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
                            );

                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&track_name)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                );
                                ui.label(
                                    egui::RichText::new(format!("Duration: {}", format_duration(duration)))
                                        .small()
                                        .color(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
                                );
                            });

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("X").on_hover_text("Remove track").clicked() {
                                    remove_idx = Some(i);
                                }

                                if ui
                                    .add_enabled(i + 1 < count, egui::Button::new("v"))
                                    .on_hover_text("Move down")
                                    .clicked()
                                {
                                    swap_pair = Some((i, i + 1));
                                }

                                if ui
                                    .add_enabled(i > 0, egui::Button::new("^"))
                                    .on_hover_text("Move up")
                                    .clicked()
                                {
                                    swap_pair = Some((i, i - 1));
                                }

                                // BPM controls
                                if ui.small_button("×2").on_hover_text("Double BPM").clicked() {
                                    plan.tracks[i].bpm = (plan.tracks[i].bpm * 2.0).clamp(40.0, 220.0);
                                    action = TrackListAction::RebuildTimeline;
                                }
                                if ui.small_button("÷2").on_hover_text("Halve BPM").clicked() {
                                    plan.tracks[i].bpm = (plan.tracks[i].bpm * 0.5).clamp(40.0, 220.0);
                                    action = TrackListAction::RebuildTimeline;
                                }

                                let mut bpm_val = plan.tracks[i].bpm;
                                let drag = egui::DragValue::new(&mut bpm_val)
                                    .speed(0.5)
                                    .range(40.0..=220.0)
                                    .suffix(" BPM");
                                if ui.add(drag).changed() {
                                    plan.tracks[i].bpm = bpm_val;
                                    action = TrackListAction::RebuildTimeline;
                                }

                                let mut is_shuffled = plan.is_track_shuffled(track_id);
                                if ui
                                    .checkbox(
                                        &mut is_shuffled,
                                        egui::RichText::new("Shuffle").color(egui::Color32::WHITE),
                                    )
                                    .on_hover_text(
                                        "Include this track's outgoing transition when shuffling style/beats",
                                    )
                                    .changed()
                                {
                                    if is_shuffled {
                                        plan.shuffle_config.excluded_track_ids.remove(&track_id);
                                        if plan.is_shuffle_active() {
                                            plan.shuffle_missing_pairs();
                                            action = TrackListAction::RebuildTimeline;
                                        }
                                    } else {
                                        plan.shuffle_config.excluded_track_ids.insert(track_id);
                                        if plan.is_shuffle_active() {
                                            plan.overrides.retain(|(out_id, _), _| *out_id != track_id);
                                            action = TrackListAction::RebuildTimeline;
                                        }
                                    }
                                }
                            });
                        });
                    });

                // Per-transition connector pill between track i and i + 1
                if i + 1 < count {
                    let next_id = plan.tracks[i + 1].id;
                    let key = (track_id, next_id);
                    let current_cfg = plan.transition_for(track_id, next_id);
                    let is_overridden = plan.overrides.contains_key(&key);

                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.label(
                            egui::RichText::new("-> Transition:")
                                .small()
                                .color(egui::Color32::from_rgb(140, 150, 170)),
                        );

                        let mut style = current_cfg.style;
                        egui::ComboBox::from_id_salt(format!("trans_style_{}_{}", track_id, next_id))
                            .selected_text(style.short_label())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for s in TransitionStyle::ALL {
                                    if ui.selectable_value(&mut style, s, s.label()).changed() {
                                        let mut cfg = current_cfg;
                                        cfg.style = style;
                                        plan.overrides.insert(key, cfg);
                                        action = TrackListAction::RebuildTimeline;
                                    }
                                }
                            });

                        let mut beats = current_cfg.beats;
                        egui::ComboBox::from_id_salt(format!("trans_beats_{}_{}", track_id, next_id))
                            .selected_text(format!("{} beats", beats))
                            .width(80.0)
                            .show_ui(ui, |ui| {
                                for b in BEAT_OPTIONS {
                                    if ui
                                        .selectable_value(&mut beats, b, format!("{} beats", b))
                                        .changed()
                                    {
                                        let mut cfg = current_cfg;
                                        cfg.beats = beats;
                                        plan.overrides.insert(key, cfg);
                                        action = TrackListAction::RebuildTimeline;
                                    }
                                }
                            });

                        if is_overridden && ui.small_button("Reset").clicked() {
                            plan.overrides.remove(&key);
                            action = TrackListAction::RebuildTimeline;
                        }
                    });
                }
            }
        });

    if let Some((a, b)) = swap_pair {
        plan.tracks.swap(a, b);
        plan.mode = MixingMode::Manual;
        plan.shuffle_missing_pairs();
        action = TrackListAction::RebuildTimeline;
    }

    if let Some(idx) = remove_idx {
        let removed = plan.tracks.remove(idx);
        plan.shuffle_config.excluded_track_ids.remove(&removed.id);
        plan.shuffle_missing_pairs();
        action = TrackListAction::RebuildTimeline;
    }

    action
}
