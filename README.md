<div align="center">

# granos by ofv

**Real-time zero-latency multi-engine granular synthesis, spectral time-stretching, and modular FX rack plugin.**

![Version](https://img.shields.io/badge/version-0.2.0-529cf8?style=flat-square)
![Formats](https://img.shields.io/badge/formats-VST3%20%7C%20CLAP-ae70f8?style=flat-square)
![Latency](https://img.shields.io/badge/latency-0.0%20ms-38b484?style=flat-square)
![Platforms](https://img.shields.io/badge/platforms-Windows%20x64%20%7C%20macOS%20ARM64-ee5662?style=flat-square)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-222?style=flat-square)

</div>

---

**granos by ofv** is a real-time audio effect written in Rust for producers, sound designers, and experimental musicians. It runs three independent processing engines in parallel with **zero reported latency** across every mode, morphs seamlessly between them via a 2D Bayer-dithered **Morph Triangle**, and feeds the result into an unlimited, drag-to-reorder modular FX rack — wrapped in a custom tactile **1:1 square-pixel Bayer 4×4 ordered-dither** interface with both Light and Dark themes.

---

## Screenshots

<p align="center">
  <img src="docs/screenshots/cloud-light.png" alt="granos by ofv — Cloud engine in Light Mode with Databend, Furnace, and Reverb FX cards" width="49%" />
  <img src="docs/screenshots/morph-dark.png" alt="granos by ofv — Dark Mode with Delay, Grain Delay, and Mod/Space FX cards" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/stretch-dark.png" alt="granos by ofv — Dark Mode with Vocoder, Resonator, and Morph Filter FX cards" width="49%" />
  <img src="docs/screenshots/preset-browser.png" alt="granos by ofv — Full-overlay Preset Browser with filters and favorites" width="49%" />
</p>

---

## What You Can Do With granos

- **Live granular textures at 0.0 ms latency** — Turn vocals, chords, drums, or full mixes into shimmering clouds, reverse swells, micro-rhythmic stutters, and evolving beds in real time.
- **Independent parked playhead scrubbing** — Freeze or scrub inside a circular audio buffer independently of the live cloud engine, with magnetic speed detents (`-2.0×` to `+2.0×`, locking smoothly to `0`, `±0.25×`, `±0.5×`, `±1.0×`, `±1.5×`, `±2.0×`).
- **Endless spectral stretching & freezing** — Capture up to **5 minutes** of audio (`12s / 30s / 60s / 2m / 5m`), zoom and drag Start/End loop handles (`S`/`E`), blur harmonics, apply spectral tilt, shimmer, and stereo width with zero host delay compensation.
- **3-Way Parallel Engine Morphing** — Blend `Cloud`, `Quantic`, and `Stretch` simultaneously on a single 2D **Morph Triangle**. Active engine tabs illuminate in proportion to their mix and smoothly merge into one continuous gradient bridge when combined, while all three playheads animate on the timeline.
- **Build custom serial FX chains** — Stack unlimited drag-to-reorder effect cards, each featuring its own real-time visualizer, per-effect factory & user presets, mix saturation control, duplicate button, and a 5-band EQ (HP, 3 peaks, LP with mouse-wheel Q control).
- **Capture & drag 24-bit WAV straight to your DAW** — Record up to **5:00** into an auto-expanding, auto-normalized stereo waveform and drag the finished 24-bit WAV directly onto your project timeline.

---

## Core Engines (Parallel · 0.0 ms Latency)

| Engine | Role | Key Controls |
| :--- | :--- | :--- |
| **Cloud** | Multi-grain stereo texture generator (up to **64 simultaneous grains**) | Grains (`1–64`), Size (`8–500 ms` + BPM Sync), Position, Spray, Pitch & Scale Quantization, Pitch Spray, Reverse, Spread, Feedback, Tone, Independent Grain Envelope & Volume |
| **Quantic** | Parked/scrubbable playhead granular engine with magnetic speed detents | Playhead, Speed (`HOLD` + `±0.25 / 0.5 / 1 / 1.5 / 2×` magnet), Size, Density, Jitter, Pitch, Pitch Jitter, Reverse, Spread, Tone, Independent Grain Envelope & Volume |
| **Stretch** | Real-time `N=16384` overlap-add spectral stretcher & harmonic freeze | Stretch (`1×–100×`), Position, Freq Blur, Spec Shift, Sub/Shimmer, Spec Gate, Spec Tilt, Stereo Width, `12s–5m` buffer, `S`/`E` loop region, timeline zoom & pan, Independent Volume |

Each engine maintains its own independent **Freeze** button and buffer — freezing one mode never locks the others.

---

## 12 Modular FX Cards

Drag the 4-dot grip to reorder cards, click **`+`** to stack unlimited instances, duplicate with one click, and automate up to 8 rack slots directly from your DAW:

1. **Databend** — Paintable 2D spectral matrix, telecom bandwidth & packet loss, decimation, bitcrush, bitrot, and pitch corruption.
2. **Furnace** — 12-mode multiband waveshaper & saturation suite (tube, tape, fuzz, fold, phase warp, diode, and clip modes) with frequency band targeting.
3. **Shaper** — 11-mode BPM-synced multiband time & modulation shaper (half-time, reverse, tape stop, volume, pan, width, filters, and editable 16-point curve).
4. **Reverb** — 8-line FDN stereo tank with shimmer pitch shift, modulation, damping, pre-delay, and low-cut.
5. **Delay** — Stereo / ping-pong delay with BPM sync or Hz rate mode, tape wow, damping, and ducking.
6. **Grain Delay** — Pitch-shifted, scattered, and reversible granular echoes with sync/Hz timing.
7. **Mod / Space** — Stereo chorus, ensemble, flanger, phaser, and Haas widener.
8. **Vocoder** — Spectral, whisper, and self-robot multi-band vocoder (8–40 bands) with live sidechain/MIDI bus routing (`MOD` / `CAR` selector across 4 aux stereo buses), formant shift, unison, and real-time band display.
9. **Resonator** — 32-stage all-pass phase disperser combined with a tuned 4-voice comb chord and inharmonic modal bank.
10. **Morph Filter** — Continuous LP/BP/HP, vocal formant, dual-peak, and comb-notch filter with envelope follower and BPM-synced LFO.
11. **Dynamics** — 3-band upward/downward dynamics processor with glue, transient shaping, and dense over-the-top hyper-compression modes.
12. **Pitch / Freq** — Formant-preserving transpose, hard pitch quantization, robot tuning, Hilbert SSB frequency shifter, and stereo ring modulator.

---

## Workflow & Modulation Features

- **4 Macro Knobs + Modulation Matrix** — `Alt+Drag` or `Alt+Click` from any Macro knob (`M1–M4`) onto any parameter to create bipolar modulation routes with animated depth rings; right-click any knob for `COPY`, `PASTE`, `RESET`, `TYPE`, `RND`, and route editing.
- **Tactile Knob Controls** — Double-click the **dial** to reset to default; double-click the **label or number** underneath to type an exact value; `Shift+Drag` for fine precision; `Ctrl+Click` to reset; magnetic integer detents on pitch/formant knobs and musical detents on Quantic Speed.
- **Full Undo / Redo** — Clickable header buttons plus `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` (`Cmd+Z` / `Cmd+Shift+Z` on macOS).
- **134 Factory Presets + 305 FX Presets** — Full-overlay Preset Browser with instant search, engine/purpose/instrument filters, custom user preset saving, and persistent **Favorites**.
- **Master Controls** — Independent `Grain Mix`, `FX Mix`, `Soft Clip`, transparent `Output` gain (no forced limiter), `FX Rack Bypass`, `Master Bypass`, **dBFS peak/RMS meter**, and selectable **Oversampling (`1x / 2x / 4x`)**.
- **5-Minute Auto-Expanding WAV Capture** — High-resolution auto-normalized waveform with Bayer 4×4 dither overlay, live `MM:SS.t` readout, and native drag-and-drop 24-bit stereo WAV export.
- **Bilingual & Themeable** — Click the **`granos`** wordmark to open Settings: toggle **English / Español**, **Reduce Animations**, and switch **Light / Dark** themes. Scale window cleanly across fixed 4:3 presets (`85% – 150%`, defaults to `125%`).

---

## Installation

### Windows (x64)
1. Download `granos-by-ofv-v0.2.0-windows-x64-installer.exe` from the [Releases](https://github.com/ofvvv/granos/releases) page.
2. Close your DAW and run the installer. It automatically installs:
   - `C:\Program Files\Common Files\VST3\granos.vst3`
   - `C:\Program Files\Common Files\CLAP\granos.clap`
3. Rescan plugins in your DAW.

### macOS (Apple Silicon / ARM64)
1. Download `granos-by-ofv-v0.2.0-macos-arm64.pkg` from [Releases](https://github.com/ofvvv/granos/releases) (or build locally with `bash packaging/macos/build_installer.sh`).
2. On first open, if Gatekeeper prompts (ad-hoc signed package), **Right-Click → Open** (or **System Settings → Privacy & Security → Open Anyway**).
3. The installer places:
   - `/Library/Audio/Plug-Ins/VST3/granos.vst3`
   - `/Library/Audio/Plug-Ins/CLAP/granos.clap`
4. Quarantine attributes are cleared automatically during installation. Rescan plugins in your DAW.

---

## Building from Source

Requires **Rust stable** (`cargo`):

```bash
# Run unit tests
cargo test --lib

# Bundle release VST3 and CLAP
cargo xtask bundle ofv_grain --release

# Windows: bundle and deploy directly to Program Files\Common Files\VST3
cargo xtask deploy

# macOS ARM64: build, ad-hoc sign, verify, and package .pkg installer
bash packaging/macos/build_installer.sh
```

Output bundles are placed in `target/bundled/granos.vst3` and `target/bundled/granos.clap`.

---

## License

Licensed under **GPL-3.0-or-later**. Crafted by **ofv**.
