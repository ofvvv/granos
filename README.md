<div align="center">

# granos by ofv

**Real-time, zero-latency granular processor, spectral time-stretcher, and modular FX rack.**

![Version](https://img.shields.io/badge/version-0.3.1-529cf8?style=flat-square)
![Formats](https://img.shields.io/badge/formats-VST3%20%7C%20CLAP-ae70f8?style=flat-square)
![Latency](https://img.shields.io/badge/latency-0.0%20ms-38b484?style=flat-square)
![Platforms](https://img.shields.io/badge/platforms-Windows%20x64%20%7C%20macOS%20ARM64-ee5662?style=flat-square)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-222?style=flat-square)

**[Downloads (Windows & macOS)](https://github.com/ofvvv/granos/releases/tag/v0.3.1)** · **[User Manual](MANUAL.md)** · **[Screenshots](#screenshots)**

**English** · [Español](README.es.md)

</div>

---

**granos by ofv** transforms any incoming audio — vocals, chords, drums, guitars, or full mixes — into evolving textures, rhythmic stutters, endless atmospheric pads, and warped sound design in real time.

Every engine runs with **zero reported latency**, can be **frozen independently**, and blends seamlessly into the others. Feed the result into an unlimited chain of 12 stackable effects, shape everything with macros and automation, and record up to **5 minutes** of processed audio straight back into your project timeline.

---

## Screenshots

<p align="center">
  <img src="docs/screenshots/cloud-light.png" alt="granos by ofv — Cloud engine in Light Mode with Furnace Erosion, Glitcher merged blocks, and Dynamics" width="49%" />
  <img src="docs/screenshots/morph-dark.png" alt="granos by ofv — Dark Mode with 3-way Morph, dynamic logo glow, Delay, Grain Delay, and Spacer" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/stretch-dark.png" alt="granos by ofv — Stretch engine in Dark Mode with Vocoder, Resonator, and Morph" width="49%" />
  <img src="docs/screenshots/preset-browser.png" alt="granos by ofv — Integrated full-canvas Preset Browser with search, filters, and favorites" width="49%" />
</p>

---

## What You Can Create

- **Lush granular clouds & shimmer tails** — Scatter up to 64 stereo grains with tempo sync, pitch quantization (octaves, fifths, scales), reverse playback, and feedback.
- **Glitchy chops & parked playhead textures** — Lock playback onto a single slice of audio, scrub through it manually, or drift forward and backward with magnetic speed stops (`HOLD`, `±0.25×`, `±0.5×`, `±1.0×`, `±1.5×`, `±2.0×`).
- **Infinite ambient drones & spectral washes** — Capture up to **5 minutes** of audio, loop any start/end region (`S`/`E`), blur frequencies, add harmonic shimmer, and freeze moments indefinitely.
- **Seamless 3-engine hybrids** — Blend **Cloud**, **Quantic**, and **Stretch** simultaneously with the **Morph Triangle** so all three textures play and crossfade together smoothly.
- **Deep sound-shaping FX chains** — Stack as many of the **12 modular effects** as you want in any order. Every card defaults to `100%` wet when added and includes its own mix knob, live display, presets, duplicate button, and a built-in 5-band EQ. Bypassing the rack turns cards grayscale with subtle rising heat-haze distortion while keeping the toggle accessible.
- **Instant resampling** — Hit **REC** at the bottom, capture up to **5:00** of audio with an auto-scaling waveform, and drag the finished 24-bit WAV straight into your session.

---

## Quick Start (60 Seconds)

1. **Load `granos`** on any audio track, instrument, or bus and press play.
2. **Pick a preset** from the top bar (134 factory presets across pads, leads, drums, vocals, and bass) or drag the **Morph Triangle** to blend the three engines.
3. **Click `+` in the FX Chain** to add distortion, glitch, reverb, delay, vocoding, filtering, or dynamics. Drag the 4-dot handle on any card to reorder the chain.
4. **Hit `REC`** at the bottom whenever you hear a texture you love, then drag the exported WAV directly into your track.

For a complete walkthrough of every engine, effect, modulation workflow, and shortcut, read the **[User Manual (MANUAL.md)](MANUAL.md)**.

---

## Key Features

- **3 Parallel Zero-Latency Engines**: `Cloud`, `Quantic`, and `Stretch` — each with independent **Freeze**, volume trim, and grain shaping (`Cloud` & `Quantic`).
- **12 Stackable Modular FX**:
  - **Databend** — Spectral band painting, telecom filtering, packet loss, decimation, bitcrush, and pitch corruption.
  - **Furnace** — 14-mode multiband saturation & distortion (tube, tape, fuzz, wavefold, phase warp, clipping, plus **Erosion Sine & Erosion Noise** with draggable frequency graph).
  - **Glitcher** — 11-mode tempo-synced multiband glitch & time processor (half-time default, reverse, tape stop, stretch, pitch down, drag-to-merge multi-step sequencer blocks, and editable 16-point curve).
  - **Reverb** — Lush stereo tank with shimmer pitch, modulation, damping, and pre-delay.
  - **Delay** — Stereo / ping-pong delay with tempo sync or Hz mode, wow, damping, and ducking.
  - **Grain Delay** — Pitch-shifted, scattered, and reversible granular echoes.
  - **Spacer** — Chorus, ensemble, flanger, phaser, and stereo widener.
  - **Vocoder** — Spectral, whisper, and self-robot modes (8–40 bands) with external sidechain/MIDI bus routing (`MOD` / `CAR`).
  - **Resonator** — Multi-stage phase disperser paired with a tuned chord/modal resonator bank.
  - **Morph** — LP/BP/HP, vocal formant, dual-peak, and comb-notch filter with envelope follower and synced LFO.
  - **Dynamics** — 3-band upward/downward compression, **Opto** warm optical leveling, glue, and transient shaping with interactive Low/Mid/High threshold sliders.
  - **Shifter** — Formant-preserving transpose, pitch quantize, robot mode, frequency shifter, and ring modulator.
- **Modulation & Macros**: 4 macro knobs (`M1–M4`) with drag-to-assign routing (`Alt+Drag` / `Alt+Click`), bipolar depth rings, and right-click parameter actions (`Copy`, `Paste`, `Reset`, `Type`, `Randomize`).
- **134 Factory Presets + 309 FX Presets**: Integrated full-canvas browser with search, filters, custom user preset saving, and persistent favorites.
- **Flexible Master & Workflow**: Independent `Grain Mix` and `FX Mix`, soft clipper, transparent output gain (no forced limiter), `1x / 2x / 4x` oversampling, bypass toggles, peak/RMS dBFS meter, `INIT` reset, and full **Undo / Redo** (`Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z`).
- **Clean, Accessible Interface**: Light and Dark themes, crisp retro-styled visuals, bilingual **English / Español** UI, reduced-animation toggle, automatic GitHub updates (toggleable in Settings), and scalable 4:3 window sizes (`85% – 150%`).

---

## Installation

### Windows (x64)
1. Download **`granos-by-ofv-v0.3.1-windows-x64-installer.exe`** from the [v0.3.1 Release](https://github.com/ofvvv/granos/releases/tag/v0.3.1).
2. Close your DAW and run the installer. It installs:
   - `C:\Program Files\Common Files\VST3\granos.vst3`
   - `C:\Program Files\Common Files\CLAP\granos.clap`
3. Rescan plugins in your DAW.

### macOS (Apple Silicon / ARM64)
1. Download **`granos-by-ofv-v0.3.1-macos-arm64.pkg`** from the [v0.3.1 Release](https://github.com/ofvvv/granos/releases/tag/v0.3.1).
2. On first open, if macOS displays a security prompt (the package is ad-hoc signed), **Right-Click → Open** (or **System Settings → Privacy & Security → Open Anyway**).
3. The installer places:
   - `/Library/Audio/Plug-Ins/VST3/granos.vst3`
   - `/Library/Audio/Plug-Ins/CLAP/granos.clap`
4. Quarantine flags are cleared automatically during install. Rescan plugins in your DAW.

---

## Building from Source

Requires **Rust stable**:

```bash
# Run unit tests
cargo test --lib

# Bundle release VST3 and CLAP
cargo xtask bundle ofv_grain --release

# Windows: bundle and install directly to Program Files\Common Files\VST3
cargo xtask deploy

# macOS ARM64: build, sign, verify, and package .pkg installer
bash packaging/macos/build_installer.sh
```

Built plugins appear in `target/bundled/granos.vst3` and `target/bundled/granos.clap`.

---

## Disclaimer

The source code for **granos by ofv** was not written manually by the author — it was generated and developed with **AI assistance**. Creative direction, design choices, feature ideas, curation, and real-world testing were led by **ofv**.

Because this project is shared openly "as is", please back up your sessions before trying new builds and report any bugs or suggestions via GitHub Issues.

---

## License

Licensed under **GPL-3.0-or-later**. Crafted by **ofv**.
