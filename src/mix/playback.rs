use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::RwLock;

use crate::audio::TARGET_SAMPLE_RATE;
use crate::mix::timeline::MixTimeline;

pub struct PlaybackEngine {
    timeline: Arc<RwLock<Arc<MixTimeline>>>,
    playhead_frame: Arc<AtomicUsize>,
    is_playing: Arc<AtomicBool>,
    volume_bits: Arc<AtomicUsize>, // f32 bits
    _stream: Option<cpal::Stream>,
}

impl PlaybackEngine {
    pub fn new() -> Result<Self, String> {
        let timeline = Arc::new(RwLock::new(Arc::new(MixTimeline::empty())));
        let playhead_frame = Arc::new(AtomicUsize::new(0));
        let is_playing = Arc::new(AtomicBool::new(false));
        let volume_bits = Arc::new(AtomicUsize::new(0.85_f32.to_bits() as usize));

        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "No default audio output device found".to_string())?;

        let config = cpal::StreamConfig {
            channels: 2,
            sample_rate: cpal::SampleRate(TARGET_SAMPLE_RATE),
            buffer_size: cpal::BufferSize::Default,
        };

        let tl_cb = Arc::clone(&timeline);
        let pos_cb = Arc::clone(&playhead_frame);
        let playing_cb = Arc::clone(&is_playing);
        let vol_cb = Arc::clone(&volume_bits);

        let stream = device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    if !playing_cb.load(Ordering::Relaxed) {
                        data.fill(0.0);
                        return;
                    }

                    let tl = { tl_cb.read().clone() };
                    let total = tl.total_frames;
                    let cur = pos_cb.load(Ordering::Relaxed);
                    if cur >= total || total == 0 {
                        playing_cb.store(false, Ordering::Relaxed);
                        data.fill(0.0);
                        return;
                    }

                    tl.render_block(cur, data);
                    let vol = f32::from_bits(vol_cb.load(Ordering::Relaxed) as u32);
                    if (vol - 1.0).abs() > 1e-4 {
                        for s in data.iter_mut() {
                            *s *= vol;
                        }
                    }

                    let frames = data.len() / 2;
                    let next = (cur + frames).min(total);
                    pos_cb.store(next, Ordering::Relaxed);
                    if next >= total {
                        playing_cb.store(false, Ordering::Relaxed);
                    }
                },
                |err| eprintln!("Audio stream error: {}", err),
                None,
            )
            .map_err(|e| format!("Failed to build audio stream: {}", e))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start audio stream: {}", e))?;

        Ok(Self {
            timeline,
            playhead_frame,
            is_playing,
            volume_bits,
            _stream: Some(stream),
        })
    }

    pub fn set_timeline(&self, tl: Arc<MixTimeline>) {
        let total = tl.total_frames;
        *self.timeline.write() = tl;
        let cur = self.playhead_frame.load(Ordering::Relaxed);
        if cur > total {
            self.playhead_frame.store(0, Ordering::Relaxed);
        }
    }

    pub fn play(&self) {
        let total = self.timeline.read().total_frames;
        if total == 0 {
            return;
        }
        if self.playhead_frame.load(Ordering::Relaxed) >= total {
            self.playhead_frame.store(0, Ordering::Relaxed);
        }
        self.is_playing.store(true, Ordering::Relaxed);
    }

    pub fn pause(&self) {
        self.is_playing.store(false, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.is_playing.store(false, Ordering::Relaxed);
        self.playhead_frame.store(0, Ordering::Relaxed);
    }

    pub fn seek(&self, frame: usize) {
        let total = self.timeline.read().total_frames;
        self.playhead_frame
            .store(frame.min(total), Ordering::Relaxed);
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing.load(Ordering::Relaxed)
    }

    pub fn playhead_frame(&self) -> usize {
        self.playhead_frame.load(Ordering::Relaxed)
    }

    pub fn set_volume(&self, vol: f32) {
        self.volume_bits
            .store(vol.clamp(0.0, 1.0).to_bits() as usize, Ordering::Relaxed);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed) as u32)
    }
}
