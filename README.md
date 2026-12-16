# Groover — Auto DJ Mixer

**Turn your tracklist into a seamless, beat-matched DJ set in seconds.**

[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey)](#getting-started)
[![Audio](https://img.shields.io/badge/Export-MP3-blue)](#features)

Groover is a fast, native desktop app that takes the guesswork out of mixing. Drop in your tracks, let Groover automatically detect tempos and cue points, preview your transitions live on an interactive waveform timeline, and export a studio-ready MP3 set.

![Groover — Auto DJ Mixer](assets/screenshot.png)

---

## How It Works

1. **Drop in Your Tracks** — Drag and drop MP3 or WAV files straight into the queue. Groover automatically analyzes BPM, beat offsets, and silence-trimmed cue points (`-50 dB` threshold).
2. **Customize the Vibe** — Preview your mix on the live interactive timeline, reorder tracks, and pick from 15 pro-style DJ transitions.
3. **Export & Share** — Listen in real time or render your finished set to a high-quality MP3 with selectable bitrates.

---

## Features

- **Smart Track Analysis** — Instant BPM detection, beat-grid alignment, automatic cue-in / cue-out trimming, and stereo waveform visualization.
- **Real-Time Interactive Timeline** — See every track, waveform, and transition overlap at a glance, with live playback scrubbing.
- **Flexible Mixing Modes** — Choose how tracks flow together with configurable beat-matching and transition timing.
- **Background MP3 Export** — Render your full mix to MP3 without blocking the UI, complete with selectable bitrates and live progress tracking.
- **Native Desktop Performance** — Lightweight, responsive interface with zero browser bloat.

---

## 15 Built-In DJ Transitions

Mix smoothly or bring the energy—Groover includes 15 custom stereo DSP transitions:

- **Smooth Blends**
  - `EqualPower` — Classic balanced crossfade
  - `BassSwap` — Clean low-end swap so kicks never clash
  - `ThreeBandCascade` — Staggered low, mid, and high-frequency handoff
  - `LowPassOut` / `HighPassIn` — Gradual frequency-sculpted fades
- **Energy & Drops**
  - `HardCut` — Instant, punchy beat-matched switch
  - `DropSilence` — Dramatic brief pause before the next drop
  - `BeatStutter` — Rhythmic stutter into the incoming track
  - `TapeStop` / `Backspin` — Vinyl-style slowdown and rewind effects
- **Creative FX**
  - `FilterSweep` — Sweeping resonant filter transition
  - `EchoOut` — Trailing stereo delay fade-out
  - `ReverbWash` — Lush spatial wash between tracks
  - `PhaserSweep` — Sweeping stereo phaser modulation
  - `LoFiCrush` — Gritty bit-crushed texture transition

---

## Installation on macOS

### Quick Install (One-Liner)

Download the pre-built Apple Silicon (`arm64`) binary for `v1.1.0` directly from GitHub Releases into `~/.local/bin/groover`:

```bash
mkdir -p ~/.local/bin && \
curl -fsSL https://github.com/delta-orchid/groover/releases/download/v1.1.0/groover -o ~/.local/bin/groover && \
chmod +x ~/.local/bin/groover
```

Make sure `~/.local/bin` is in your `$PATH` (for example, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc`).

> **macOS Gatekeeper Note:** If macOS kills the unnotarized binary on first run
> (`terminated by signal SIGKILL`), apply the fixes below. On macOS 15+ (Sequoia)
> the blocking attribute is `com.apple.provenance`, not `com.apple.quarantine`:
>
> ```bash
> # macOS 15+ (Sequoia): remove the provenance attribute
> xattr -d com.apple.provenance ~/.local/bin/groover
>
> # If it is still SIGKILLed, ad-hoc re-sign (this is often the step that fixes it):
> codesign -s - --force ~/.local/bin/groover
>
> # Pre-Sequoia macOS: remove the quarantine attribute
> xattr -d com.apple.quarantine ~/.local/bin/groover
> ```
>
> Diagnose with `xattr -l ~/.local/bin/groover`.

### Building from Source

#### Prerequisites

- [Rust toolchain](https://rustup.rs/) (stable)
- System audio libraries required by `cpal` (e.g., CoreAudio on macOS, ALSA on Linux)

#### Build & Run

```bash
git clone https://github.com/delta-orchid/groover.git
cd groover
cargo build --release
```

---

## Under the Hood

For developers curious about how Groover is built:

| Layer | Crate / Technology |
| :--- | :--- |
| **Language** | Rust (2021 Edition) |
| **GUI** | `eframe` / `egui` (`0.29`) |
| **Audio Decoding** | `symphonia` (MP3, WAV, PCM) |
| **Audio Playback** | `cpal` |
| **MP3 Encoding** | `mp3lame-encoder` |
| **Concurrency** | `crossbeam-channel`, `parking_lot` |

<details>
<summary>Project Structure</summary>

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

</details>
