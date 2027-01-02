# granos by ofv — User Manual

**English** · [Español](MANUAL.es.md)

Welcome to **granos by ofv** (`v0.3.1`), a real-time granular processor, spectral time-stretcher, and modular effects rack. This guide covers everything you need to start shaping sounds quickly and dive deep into modulation, resampling, and sound design.

---

## 1. Signal Flow Overview

Audio moves through **granos** in a simple, predictable path:

```text
Input Audio (L/R)
   │
   ├── Cloud Engine    (0.0 ms latency) ──┐
   ├── Quantic Engine  (0.0 ms latency) ──┼── Morph Triangle Blend ── Grain Mix (Dry / Wet)
   └── Stretch Engine  (0.0 ms latency) ──┘
                                                  │
                                                  ▼
                                   Modular FX Chain (unlimited serial cards)
                                                  │
                                                  ▼
                                         FX Mix (Dry / Wet)
                                                  │
                                                  ▼
                                   Soft Clip ── Output Gain (dB)
                                                  │
                                                  ├── Main Output (L/R)
                                                  └── Live Recorder (up to 5:00 WAV)
```

Notice that **Grain Mix** and **FX Mix** are independent: even if you turn **Grain Mix** down to `0%`, your FX chain keeps processing the dry incoming signal.

---

## 2. The Header Bar

- **`granos` wordmark (top-left)** — Click to open **Settings** (switch between **English / Español**, toggle **Reduce Animations**, and control **Auto-Update** from GitHub).
- **`CLOUD` / `QUANTIC` / `STRETCH` tabs** — Click a tab to edit that engine's controls.
  - A tab's **underline** shows which engine you are currently *viewing*.
  - A tab's **color** shows whether that engine is actively *sounding*: completely gray means `0%`, and active modes light up proportionally to their mix percentage. When two neighboring modes run together, their tabs smoothly blend into one bridge.
- **Preset bar (`<` / name / `>`)** — Step through presets or click the preset name to open the full **Preset Browser**.
- **Undo / Redo arrows** — Step backward or forward through changes (also `Ctrl+Z` / `Ctrl+Shift+Z` on Windows, `Cmd+Z` / `Cmd+Shift+Z` on macOS).
- **Live Info Strip** — Hover over any knob, button, or control to read what it does right in the header. Long descriptions scroll automatically after a short pause.
- **`INIT`** — Resets all engines, Morph, FX chain, macros, and levels back to a clean starting state (undoable with Undo).
- **Scale button (`125%`)** — Cycles the fixed 4:3 window scale (`85%`, `100%`, `125%`, `150%`). Your preference is saved automatically.
- **Sun / Moon button** — Switches between Light and Dark themes (saved automatically).

---

## 3. The Three Engines

All three engines run **simultaneously with 0.0 ms latency** and keep their own independent **Freeze** button and buffer — freezing one engine never locks the others.

### Cloud (Multi-Grain Textures)
Continuously spawns up to **64 overlapping stereo grains** from the live audio buffer. Ideal for shimmering tails, stereo widening, dense pads, and evolving atmospheres.

- **Grains (`1–64`)** — Sets the maximum number of active grains playing at once (displayed as `active / max`).
- **Size (`8–500 ms`)** — Length of each grain. Shorter sizes feel gritty and percussive; longer sizes feel smooth and lush. Works in both `Free` and tempo-synced (`Sync`) modes.
- **Position** — Where in the audio buffer grains are pulled from. Drag directly on the top waveform to scrub (dragging right moves the playhead right).
- **Spray** — Randomizes where each grain grabs audio around the playhead for natural, drifting textures.
- **Pitch & Scale** — Transposes grains in semitones (`±24 st`) and quantizes random pitch scatter (`P.Spray`) to octaves, fifths, chords, or scales.
- **Reverse** — Probability that a grain plays backward.
- **Spread** — Stereo panning width across grains.
- **Fdbk** — Feeds Cloud's output back into the buffer for cascading, endless tails.
- **Tone** — Dark-to-bright tilt filter across the grains.
- **Vol** — Independent volume trim (`-24 dB` to `+12 dB`) for balancing Cloud against the other engines.
- **Grain Shape** — Independent envelope curve selector (`Hann`, `Tukey`, `Triangle`, `Pluck`, `Swell`, `Perc`, etc.) with draggable attack/hold/curve handles.

### Quantic (Parked Playhead & Magnetic Scrub)
Designed for rhythmic chopping, locking onto a single vowel or note, and expressive live scrubbing.

- **Playhead** — Manually parks or drags the reading position across the waveform.
- **Speed** — Controls playhead drift speed from `-2.0×` (reverse) to `+2.0×` (forward). Dragging locks magnetically onto musical stops (`HOLD`, `±0.25×`, `±0.5×`, `±1.0×`, `±1.5×`, `±2.0×`). Hold **`Shift`** to slide freely between stops.
- **Size & Density** — Grain duration and how frequently new grains trigger.
- **Jitter & P.Jit** — Randomizes timing position and pitch per grain.
- **Reverse / Spread / Tone / Vol** — Same roles as Cloud, kept completely independent.
- **Grain Shape** — Quantic has its own separate grain envelope independent from Cloud.

### Stretch (Spectral Time-Stretch & Freeze)
Turns any sound into smooth, endless harmonic washes without granular stutter.

- **Buffer Length (`12s / 30s / 60s / 2m / 5m`)** — Choose how much audio history Stretch keeps.
- **Loop Handles (`S` / `E`)** — Drag the Start and End markers on the timeline to focus stretching on a specific section.
- **Timeline Zoom & Pan** — Use your mouse wheel (or `+` / `-` / `1x` buttons) to zoom in on the Stretch waveform; hold **`Shift` + Drag** (or middle-click drag) to pan left and right.
- **Stretch (`1.0× – 100×`)** — How much time is slowed down and smeared.
- **Position** — Where inside the `S–E` loop region Stretch reads.
- **Freq Blur** — Smooths out transients and blends harmonics together for silky pads.
- **Shift / Sub-Shim** — Spectral frequency shifting and lower/upper octave harmonic sheen.
- **Gate / Tilt / Width / Vol** — Removes quiet background noise (`Gate`), tilts tonal balance (`Tilt`), widens stereo field (`Width`), and balances output (`Vol`).

---

## 4. Blending with the Morph Triangle

Located to the right of the engine controls, the **Morph Triangle** lets you play any combination of **Cloud**, **Quantic**, and **Stretch** simultaneously:

- **Click or drag** anywhere inside the triangle to blend all three engines smoothly.
- **Click a corner label** (`CLOUD`, `QUANTIC`, `STRETCH`) to snap instantly to `100%` of that engine.
- **Double-click inside the triangle** to center at a balanced `33% / 34% / 33%` blend.
- Hover over the triangle to read exact live percentages in the top info strip.
- Active engines also appear on the top waveform as smoothly fading colored playheads so you can see where every engine is reading.

---

## 5. The Modular FX Chain

Click **`+ ADD FX`** to stack as many effects as you want in series.

### Working with FX Cards
- **Reorder** — Drag the **4-dot grip** next to an effect's name and drop it anywhere in the chain.
- **Scroll** — Use the mouse wheel over the FX area to pan horizontally when you have many cards.
- **Mix** — Every card defaults to `100%` wet when added (`0%` = completely dry and desaturated gray, `100%` = fully wet).
- **Per-FX Presets** — Each card has its own preset dropdown and **`SAVE`** button for storing your favorite single-effect settings.
- **Duplicate / Delete** — Click the copy icon in the card header to duplicate an effect with all its settings, or `x` to remove it.
- **Built-in 5-Band EQ** — Every card ends with a flat 5-band EQ (High-Pass, 3 Peaking bands, Low-Pass). Drag nodes to shape tone and scroll the **mouse wheel** over a node to adjust its **Q (width)**.
- **Bypass** — Click the **`FX`** toggle above the chain to compare processed vs unprocessed rack output. While bypassed, FX cards turn grayscale with a subtle rising heat-haze distortion while keeping the **`FX`** button completely unobstructed.
- **DAW Automation** — Up to 8 FX slots automatically expose their controls to your host for automation lanes.

### The 12 Effects

| Effect | What It Does |
| :--- | :--- |
| **Databend** | Paint directly across a 2D frequency grid to drop out, glitch, or reshape bands. Includes telecom bandwidth filtering, packet loss, decimation, bitcrush, bitrot, and pitch corruption. |
| **Furnace** | 14 saturation and distortion flavors (tube, tape, fuzz, fold, phase warp, diode, hard clip, plus **Erosion Sine & Erosion Noise** with draggable frequency directly on the visualizer) that can target `Full`, `Lows`, `Mids`, or `Highs`. |
| **Glitcher** | 11 tempo-synced rhythmic and glitch modes including half-time (default), reverse, tape stop, stretch, pitch down, volume pumping, pan, stereo width, and filters. Drag across 2+ sequencer tiles to merge them into one continuous block, or shape the editable 16-point curve. |
| **Reverb** | Spacious stereo tank with size, decay, damping, shimmer pitch shift, modulation, pre-delay, and low-cut. |
| **Delay** | Clean or warm stereo/ping-pong delay with tempo sync or free **Hz** rate control, wow wobble, damping, and input ducking. |
| **Grain Delay** | Breaks delay echoes into pitched, scattered, and reversible micro-grains with sync or **Hz** rate control. |
| **Spacer** | Chorus, ensemble, flanger, phaser, and Haas stereo widener. |
| **Vocoder** | Separates sound into 8–40 resonant bands in **Spectral**, **Whisper**, or **Self-Robot** modes. Toggle **`MIDI`** / sidechain and pick **`MOD`** (modulator) and **`CAR`** (carrier) across your DAW's main input or up to 4 aux stereo buses. |
| **Resonator** | Combines a 32-stage all-pass phase disperser with a tuned 4-voice chord resonator and inharmonic modal bank. |
| **Morph** | Smoothly morphs between low-pass/band-pass/high-pass, vocal formant vowels, dual-peak, and comb-notch shapes driven by an envelope follower and synced LFO. |
| **Dynamics** | 3-band upward/downward compressor with **Opto** warm optical leveling, glue, transient punch, and interactive Low/Mid/High threshold sliders directly inside the display. |
| **Shifter** | Formant-preserving pitch transpose, chromatic hard tune, robot tuning, stereo Hilbert frequency shift, and ring modulation. |

---

## 6. Macros & Modulation

The bottom-left **MACROS** panel gives you 4 global macro knobs (`M1–M4`) that can modulate any knob in the plugin — including FX card parameters.

- **Assign by dragging**: Hold **`Alt`**, click a macro (`M1–M4`), and drag onto any target knob.
- **Assign by clicking**: Hold **`Alt`** and click a macro to enter Learn mode, then click the target knob you want to control. Press **`Esc`** to cancel.
- **Edit or remove routes**: Right-click any modulated knob to adjust its bipolar modulation depth, remove a single route, or clear all routes on that knob.
- **Right-click menu (any knob)**: Quickly **`COPY`**, **`PASTE`**, **`RESET`**, **`TYPE`** an exact value, or **`RND`** (randomize).

---

## 7. Presets, Favorites & Undo/Redo

Click the preset name in the header to transform the workspace into the integrated full-canvas **Preset Browser** (click **`<- SYNTH`** to return):

- **Search** instantly by preset name or description.
- **Filter** by **Engine** (`Cloud`, `Quantic`, `Stretch`), **Purpose** (Pads, Glitch, Texture, Lo-Fi, Space, Pitch, Freeze), or **Instrument** (Leads, Chords, Drums, Hats, Snares, Bass, Vocals, etc.).
- **Favorites** — Click the star icon on any factory or user preset to bookmark it and filter by **Favorites**.
- **Save Your Own** — Click **`SAVE CURRENT`** to store the entire plugin state (all 3 engines, Morph position, FX chain, macros, and modulation routes).
- **Double-click** any preset to load it and close the browser immediately.

---

## 8. Recording & Exporting Audio (Up to 5:00)

The bottom capture bar lets you resample **granos** straight into your DAW without bouncing or freezing tracks:

1. Click **`REC`** to start recording. The waveform expands continuously to fit the full bar and automatically normalizes its height so even quiet ambient textures stay clearly visible.
2. Click **`STOP`** when finished (recording also stops automatically at **5:00**).
3. Drag the button on the right directly onto your DAW playlist/timeline to drop a clean **24-bit stereo WAV** with subtle 10 ms fade-in/out.
4. Click **`DIR`** to open the folder containing your saved captures.
5. Use **`1x / 2x / 4x`** in the bottom-right corner to toggle global oversampling.

---

## 9. Master Section

- **Output Meter (dBFS)** — Real-time stereo peak/RMS readout with peak-hold ticks and a `CLIP` warning flag at `0 dBFS`.
- **Grain Mix** — Blends dry input with the combined output of the 3 granular/spectral engines.
- **FX Mix** — Blends dry/wet across the entire serial FX rack.
- **Soft Clip** — Optional gentle saturation curve at the very end of the chain.
- **Output** — Transparent final gain control (`-24 dB` to `+12 dB`). There is no hidden limiter on the output.
- **`ON` / `BYP` button** — Master bypass toggle.

---

## 10. Keyboard & Mouse Shortcuts

| Action | Gesture |
| :--- | :--- |
| Reset a knob to default | **Double-click the dial** or **`Ctrl+Click`** (`Cmd+Click` on macOS) |
| Type an exact value | **Double-click the label or number** below a knob |
| Fine precision drag | **`Shift` + Drag** (also bypasses magnetic detents on Pitch & Speed) |
| Small nudge | **Mouse wheel** over any knob |
| Adjust EQ band Q (width) | **Mouse wheel** over an EQ node |
| Assign macro modulation | **`Alt` + Drag** or **`Alt` + Click** from `M1–M4` to any knob |
| Knob options menu | **Right-click** any knob (`COPY / PASTE / RESET / TYPE / RND` + mod routes) |
| Reorder FX card | Drag the **4-dot grip** beside the effect name |
| Scroll FX chain horizontally | **Mouse wheel** over the FX rack |
| Zoom / pan Stretch timeline | **Mouse wheel** to zoom · **`Shift` + Drag** to pan |
| Undo | **`Ctrl+Z`** (`Cmd+Z` on macOS) |
| Redo | **`Ctrl+Shift+Z`** or **`Ctrl+Y`** (`Cmd+Shift+Z` on macOS) |
| Cancel modulation Learn | **`Esc`** |
