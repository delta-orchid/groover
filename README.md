# Groover — Auto DJ Mixer

A native, real-time **automated DJ mixing** desktop application written in Rust. Drop in your tracks, and Groover automatically analyzes tempo and cue points, beat-matches transitions with custom DSP effects, lets you preview the mix live on an interactive timeline, and exports the final set to MP3.

![Groover — Auto DJ Mixer](assets/screenshot.png)

---

## Highlights

- **Automatic Track Analysis** — Detects BPM, beat offsets, and silence-trimmed cue-in / cue-out points (`-50 dB` threshold), and generates stereo waveform peaks.
- **15 DJ Transition Styles** — Custom-built stereo DSP transitions including `EqualPower`, `BassSwap`, `FilterSweep`, `EchoOut`, `HardCut`, `TapeStop`, `Backspin`, `ReverbWash`, `LowPassOut`, `HighPassIn`, `BeatStutter`, `ThreeBandCascade`, `PhaserSweep`, `LoFiCrush`, and `DropSilence`.
- **Custom Stereo DSP Pipeline** — Built from scratch with biquad filters, 3-band frequency splitting, stereo delay, phaser, reverb, and time-stretching.
- **Interactive Native UI** — Drag-and-drop track loading, live timeline visualization, track list controls, and configurable beat/mixing modes powered by `eframe` / `egui`.
- **Live Playback & MP3 Export** — Real-time audio output via `cpal` and background MP3 rendering via `mp3lame-encoder` with selectable bitrates and progress tracking.

---

## Tech Stack

| Layer | Crate / Technology |
| :--- | :--- |
| **Language** | Rust (2021 Edition) |
| **GUI** | `eframe` / `egui` (`0.29`) |
| **Audio Decoding** | `symphonia` (MP3, WAV, PCM) |
| **Audio Playback** | `cpal` |
| **MP3 Encoding** | `mp3lame-encoder` |
| **Concurrency** | `crossbeam-channel`, `parking_lot` |

---

## Project Structure

```text
src/
├── audio/
│   ├── analysis.rs      # BPM, beat-offset, cue-point & waveform peak analysis
│   └── decoder.rs       # Multi-format audio decoding (MP3, WAV, PCM)
├── dsp/
│   ├── filters.rs       # Stereo biquad, 3-band splitter, delay, phaser, reverb
│   ├── timestretch.rs   # Tempo/time-stretching
│   └── transitions.rs   # 15 DJ transition implementations
├── mix/
│   ├── timeline.rs      # Mix plan, timeline & mixing modes
│   ├── playback.rs      # Real-time cpal playback engine
│   └── export.rs        # Background MP3 export
└── ui/
    ├── app.rs           # Main application state & background worker loop
    ├── timeline_view.rs # Interactive waveform & transition timeline
    └── track_list.rs    # Track queue & controls
```

---

## Getting Started

### Prerequisites

- [Rust toolchain](https://rustup.rs/) (stable)
- System audio libraries required by `cpal` (e.g., CoreAudio on macOS, ALSA on Linux)

### Build & Run

```bash
git clone <your-repo-url>
cd groover
cargo run --release
```

1. **Add tracks** via drag-and-drop or the file picker.
2. **Preview & arrange** your mix on the interactive timeline.
3. **Export** the finished mix directly to MP3.
