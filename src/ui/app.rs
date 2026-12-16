use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui;

use crate::audio::analysis::analyze_track;
use crate::audio::decoder::decode_audio_file;
use crate::audio::{TrackData, TARGET_SAMPLE_RATE};
use crate::dsp::transitions::TransitionStyle;
use crate::mix::export::{export_mix_to_mp3, Mp3Bitrate};
use crate::mix::playback::PlaybackEngine;
use crate::mix::timeline::{MixPlan, MixTimeline, MixingMode, BEAT_OPTIONS};
use crate::ui::timeline_view::draw_timeline;
use crate::ui::track_list::{draw_track_list, TrackListAction};

static NEXT_TRACK_ID: AtomicU64 = AtomicU64::new(1);

enum BgMessage {
    TrackLoaded(Result<TrackData, String>),
    TimelineBuilt {
        generation: u64,
        timeline: Arc<MixTimeline>,
    },
    ExportProgress(f32),
    ExportDone(Result<PathBuf, String>),
}

pub struct GrooverApp {
    plan: MixPlan,
    timeline: Arc<MixTimeline>,
    playback: Option<PlaybackEngine>,
    playback_error: Option<String>,

    bg_tx: Sender<BgMessage>,
    bg_rx: Receiver<BgMessage>,
    loading_count: usize,
    timeline_gen: u64,
    building_timeline: bool,

    export_bitrate: Mp3Bitrate,
    export_progress: Option<f32>,
    status_message: String,
}

impl GrooverApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (bg_tx, bg_rx) = unbounded();
        let (playback, playback_error) = match PlaybackEngine::new() {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };

        Self {
            plan: MixPlan::new(),
            timeline: Arc::new(MixTimeline::empty()),
            playback,
            playback_error,
            bg_tx,
            bg_rx,
            loading_count: 0,
            timeline_gen: 0,
            building_timeline: false,
            export_bitrate: Mp3Bitrate::Kbps320,
            export_progress: None,
            status_message: "Ready — Drag & drop MP3 or WAV files to begin.".to_string(),
        }
    }

    fn enqueue_files(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            if ext != "mp3" && ext != "wav" {
                self.status_message = format!("Skipped unsupported file: {}", path.display());
                continue;
            }

            self.loading_count += 1;
            let tx = self.bg_tx.clone();
            thread::spawn(move || {
                let res = decode_audio_file(&path).map(|samples| {
                    let num_frames = samples.len() / 2;
                    let duration_secs = num_frames as f64 / TARGET_SAMPLE_RATE as f64;
                    let (bpm, beat_offset, cue_in, cue_out, peaks) = analyze_track(&samples);
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Unknown")
                        .to_string();
                    TrackData {
                        id: NEXT_TRACK_ID.fetch_add(1, Ordering::Relaxed),
                        path,
                        name,
                        samples: Arc::new(samples),
                        num_frames,
                        duration_secs,
                        bpm,
                        detected_bpm: bpm,
                        beat_offset_frames: beat_offset,
                        cue_in_frames: cue_in,
                        cue_out_frames: cue_out,
                        waveform_peaks: peaks,
                    }
                });
                let _ = tx.send(BgMessage::TrackLoaded(res));
            });
        }
    }

    fn rebuild_timeline(&mut self) {
        self.timeline_gen += 1;
        let generation = self.timeline_gen;
        self.building_timeline = true;
        let plan = self.plan.clone();
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            let tl = Arc::new(MixTimeline::build(&plan));
            let _ = tx.send(BgMessage::TimelineBuilt {
                generation,
                timeline: tl,
            });
        });
    }

    fn poll_background(&mut self) {
        let mut need_rebuild = false;
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgMessage::TrackLoaded(res) => {
                    self.loading_count = self.loading_count.saturating_sub(1);
                    match res {
                        Ok(track) => {
                            self.status_message =
                                format!("Loaded '{}' ({:.1} BPM)", track.name, track.bpm);
                            self.plan.tracks.push(track);
                            self.plan.apply_mixing_mode();
                            need_rebuild = true;
                        }
                        Err(e) => {
                            self.status_message = format!("Load error: {}", e);
                        }
                    }
                }
                BgMessage::TimelineBuilt {
                    generation,
                    timeline,
                } => {
                    if generation == self.timeline_gen {
                        self.building_timeline = false;
                        if let Some(pb) = &self.playback {
                            pb.set_timeline(Arc::clone(&timeline));
                        }
                        self.timeline = timeline;
                    }
                }
                BgMessage::ExportProgress(p) => {
                    self.export_progress = Some(p);
                }
                BgMessage::ExportDone(res) => {
                    self.export_progress = None;
                    match res {
                        Ok(path) => {
                            self.status_message =
                                format!("Exported MP3 to {}", path.display());
                        }
                        Err(e) => {
                            self.status_message = format!("Export failed: {}", e);
                        }
                    }
                }
            }
        }
        if need_rebuild {
            self.rebuild_timeline();
        }
    }

    fn format_time(frames: usize) -> String {
        let secs = frames / TARGET_SAMPLE_RATE as usize;
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

impl eframe::App for GrooverApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background();

        // Keep UI repainting smoothly (~30 FPS) during playback or background tasks
        if self.playback.as_ref().map(|p| p.is_playing()).unwrap_or(false)
            || self.loading_count > 0
            || self.building_timeline
            || self.export_progress.is_some()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }

        // Toggle play/pause on Spacebar when no text input is focused
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            if let Some(pb) = &self.playback {
                if pb.is_playing() {
                    pb.pause();
                } else {
                    pb.play();
                }
            }
        }

        // Handle Drag & Drop files
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.enqueue_files(dropped);
        }

        let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

        // Top Control Bar
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.heading("Groover");
                ui.separator();

                if ui.button("+ Add Tracks").clicked() {
                    if let Some(files) = rfd::FileDialog::new()
                        .add_filter("Audio", &["mp3", "wav"])
                        .pick_files()
                    {
                        self.enqueue_files(files);
                    }
                }

                ui.separator();
                ui.label("Mix Mode:");
                let mut mode = self.plan.mode;
                egui::ComboBox::from_id_salt("mix_mode")
                    .selected_text(mode.label())
                    .show_ui(ui, |ui| {
                        for m in MixingMode::ALL {
                            if ui.selectable_value(&mut mode, m, m.label()).changed() {
                                self.plan.mode = mode;
                                self.plan.apply_mixing_mode();
                                self.rebuild_timeline();
                            }
                        }
                    });

                ui.separator();
                ui.label("Default Transition:");
                let mut def_style = self.plan.default_transition.style;
                egui::ComboBox::from_id_salt("def_trans_style")
                    .selected_text(def_style.short_label())
                    .show_ui(ui, |ui| {
                        for s in TransitionStyle::ALL {
                            if ui.selectable_value(&mut def_style, s, s.label()).changed() {
                                self.plan.default_transition.style = def_style;
                                self.plan.sync_unshuffled_default_field();
                                self.rebuild_timeline();
                            }
                        }
                    });

                let mut def_beats = self.plan.default_transition.beats;
                egui::ComboBox::from_id_salt("def_trans_beats")
                    .selected_text(format!("{} beats", def_beats))
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for b in BEAT_OPTIONS {
                            if ui
                                .selectable_value(&mut def_beats, b, format!("{} beats", b))
                                .changed()
                            {
                                self.plan.default_transition.beats = def_beats;
                                self.plan.sync_unshuffled_default_field();
                                self.rebuild_timeline();
                            }
                        }
                    });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_export =
                        self.timeline.total_frames > 0 && self.export_progress.is_none();
                    if ui
                        .add_enabled(can_export, egui::Button::new("Export MP3"))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("MP3 Audio", &["mp3"])
                            .set_file_name("groover_mix.mp3")
                            .save_file()
                        {
                            let tl = Arc::clone(&self.timeline);
                            let br = self.export_bitrate;
                            let tx = self.bg_tx.clone();
                            self.export_progress = Some(0.0);
                            thread::spawn(move || {
                                let tx_prog = tx.clone();
                                let res = export_mix_to_mp3(&tl, &path, br, |p| {
                                    let _ = tx_prog.send(BgMessage::ExportProgress(p));
                                });
                                let _ = tx.send(BgMessage::ExportDone(res.map(|_| path)));
                            });
                        }
                    }

                    egui::ComboBox::from_id_salt("export_bitrate")
                        .selected_text(self.export_bitrate.label())
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for br in Mp3Bitrate::ALL {
                                ui.selectable_value(&mut self.export_bitrate, br, br.label());
                            }
                        });
                });
            });

            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(false, "Shuffle Tracks")
                    .on_hover_text("Randomize the order of tracks in the track list")
                    .clicked()
                {
                    self.plan.shuffle_tracks();
                    self.rebuild_timeline();
                }

                let mut shuffle_style = self.plan.shuffle_config.shuffle_style;
                if ui
                    .toggle_value(&mut shuffle_style, "Shuffle Style")
                    .on_hover_text("Randomly assign transition style per track")
                    .changed()
                {
                    self.plan.shuffle_config.shuffle_style = shuffle_style;
                    if shuffle_style {
                        self.plan.apply_transition_shuffle();
                    } else {
                        self.plan.handle_shuffle_toggle_off(true, false);
                    }
                    self.rebuild_timeline();
                }

                ui.menu_button(
                    format!(
                        "Styles ({}/{})",
                        self.plan.shuffle_config.allowed_styles.len(),
                        TransitionStyle::ALL.len()
                    ),
                    |ui| {
                        let mut changed = false;
                        for s in TransitionStyle::ALL {
                            let mut enabled =
                                self.plan.shuffle_config.allowed_styles.contains(&s);
                            let can_toggle =
                                !enabled || self.plan.shuffle_config.allowed_styles.len() > 1;
                            if ui
                                .add_enabled(can_toggle, egui::Checkbox::new(&mut enabled, s.label()))
                                .changed()
                            {
                                if enabled {
                                    self.plan.shuffle_config.allowed_styles.push(s);
                                } else {
                                    self.plan
                                        .shuffle_config
                                        .allowed_styles
                                        .retain(|&x| x != s);
                                }
                                changed = true;
                            }
                        }
                        if changed && self.plan.shuffle_config.shuffle_style {
                            self.plan.sanitize_shuffled_overrides();
                            self.rebuild_timeline();
                        }
                    },
                );

                let mut shuffle_beats = self.plan.shuffle_config.shuffle_beats;
                if ui
                    .toggle_value(&mut shuffle_beats, "Shuffle Beats")
                    .on_hover_text("Randomly assign transition beat count per track")
                    .changed()
                {
                    self.plan.shuffle_config.shuffle_beats = shuffle_beats;
                    if shuffle_beats {
                        self.plan.apply_transition_shuffle();
                    } else {
                        self.plan.handle_shuffle_toggle_off(false, true);
                    }
                    self.rebuild_timeline();
                }

                ui.menu_button(
                    format!(
                        "Beats ({}/{})",
                        self.plan.shuffle_config.allowed_beats.len(),
                        BEAT_OPTIONS.len()
                    ),
                    |ui| {
                        let mut changed = false;
                        for b in BEAT_OPTIONS {
                            let mut enabled =
                                self.plan.shuffle_config.allowed_beats.contains(&b);
                            let can_toggle =
                                !enabled || self.plan.shuffle_config.allowed_beats.len() > 1;
                            if ui
                                .add_enabled(
                                    can_toggle,
                                    egui::Checkbox::new(&mut enabled, format!("{} beats", b)),
                                )
                                .changed()
                            {
                                if enabled {
                                    self.plan.shuffle_config.allowed_beats.push(b);
                                } else {
                                    self.plan
                                        .shuffle_config
                                        .allowed_beats
                                        .retain(|&x| x != b);
                                }
                                changed = true;
                            }
                        }
                        if changed && self.plan.shuffle_config.shuffle_beats {
                            self.plan.sanitize_shuffled_overrides();
                            self.rebuild_timeline();
                        }
                    },
                );

                if self.plan.is_shuffle_active()
                    && ui
                        .button("Re-Shuffle Transitions")
                        .on_hover_text("Re-roll random transition styles and/or beats")
                        .clicked()
                {
                    self.plan.apply_transition_shuffle();
                    self.rebuild_timeline();
                }
            });
            ui.add_space(4.0);
        });

        // Bottom Transport & Status Bar
        egui::TopBottomPanel::bottom("transport_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let is_playing = self.playback.as_ref().map(|p| p.is_playing()).unwrap_or(false);
                let playhead = self
                    .playback
                    .as_ref()
                    .map(|p| p.playhead_frame())
                    .unwrap_or(0);

                if ui
                    .button(if is_playing { "⏸ Pause" } else { "▶ Play" })
                    .clicked()
                {
                    if let Some(pb) = &self.playback {
                        if is_playing {
                            pb.pause();
                        } else {
                            pb.play();
                        }
                    }
                }

                if ui.button("⏹ Stop").clicked() {
                    if let Some(pb) = &self.playback {
                        pb.stop();
                    }
                }

                ui.label(format!(
                    "{} / {}",
                    Self::format_time(playhead),
                    Self::format_time(self.timeline.total_frames)
                ));

                if let Some(pb) = &self.playback {
                    let mut vol = pb.volume();
                    ui.label("Vol:");
                    if ui
                        .add(egui::Slider::new(&mut vol, 0.0..=1.0).show_value(false))
                        .changed()
                    {
                        pb.set_volume(vol);
                    }
                }

                ui.separator();
                if let Some(prog) = self.export_progress {
                    ui.add(egui::ProgressBar::new(prog).text("Exporting MP3..."));
                } else if self.loading_count > 0 {
                    ui.spinner();
                    ui.label(format!("Analyzing {} track(s)...", self.loading_count));
                } else if let Some(err) = &self.playback_error {
                    ui.colored_label(egui::Color32::RED, err);
                } else {
                    ui.label(&self.status_message);
                }
            });
            ui.add_space(4.0);
        });

        // Central Area: Visual Mix Timeline + Track Queue
        egui::CentralPanel::default().show(ctx, |ui| {
            let playhead = self
                .playback
                .as_ref()
                .map(|p| p.playhead_frame())
                .unwrap_or(0);

            if let Some(seek_frame) =
                draw_timeline(ui, &self.timeline, &self.plan.tracks, playhead)
            {
                if let Some(pb) = &self.playback {
                    pb.seek(seek_frame);
                }
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);

            match draw_track_list(ui, &mut self.plan) {
                TrackListAction::RebuildTimeline => self.rebuild_timeline(),
                TrackListAction::None => {}
            }
        });

        // Drag & Drop Overlay
        if is_hovering_files {
            egui::Area::new(egui::Id::new("drop_overlay"))
                .fixed_pos(egui::pos2(0.0, 0.0))
                .show(ctx, |ui| {
                    let screen = ctx.screen_rect();
                    ui.painter().rect_filled(
                        screen,
                        0.0,
                        egui::Color32::from_rgba_unmultiplied(20, 40, 80, 160),
                    );
                    ui.painter().text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        "Drop MP3 / WAV Tracks Here",
                        egui::FontId::proportional(26.0),
                        egui::Color32::WHITE,
                    );
                });
        }
    }
}
