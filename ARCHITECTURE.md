# granos — Architecture & Design System (v14)

Native Rust VST3 / CLAP multi-engine granular synthesis, spectral time-stretch, and modular serial FX rack plugin built with `nih-plug`, `egui-baseview`, `egui 0.31.1`, `arc-swap`, and `rustfft`.

---

## 1. Signal Flow & Threading Architecture

```
Host Audio In (L/R)
   │
   ▼
StereoRingBuffer (12s circular buffer, Hermite cubic interp, sub-ULP safe wrap)
   │   ├── Cloud Engine (0 ms latency, up to 64 simultaneous grains, Little's-Law spawn coupling, independent playhead)
   │   ├── Quantic Engine (0 ms latency, parked/scrubbable playhead, independent playhead)
   │   │      └── Parallel Morph crossfade (0 ms, preserved across mode switches)
   │   └── Stretch Engine (N=16384 FFT spectral freeze/wash, 12s wide capture, PDC reported)
   │
   ▼  (Grain Mix: independent dry/wet)
RackEngine (unlimited serial FX cards, ArcSwap lock-free hot-swap via RackBridge)
   │   ├── Databend   (12-band x 24-col spectral paint, telecom, packet loss, decimate, crush, bitrot, pitch)
   │   ├── Furnace    (multi-mode waveshaper: Tube / Tape / Fuzz / Fold / Warp, multiband target)
   │   ├── Shaper     (11-mode multiband shaper: Vol, Half-Time, Time Warp, Reverse, Tape Stop, LP/HP/BP Filter, Pan, Width, V+F + 16-point curve)
   │   ├── Reverb     (8-line FDN tank with shimmer pitch shift, modulation, predelay)
   │   ├── Delay      (stereo/ping-pong tape delay with sync, wow, damp, ducking)
   │   ├── GrainDelay (pitched/scattered/reversed granular echo)
   │   └── ModSpace   (Chorus / Ensemble / Flanger / Phaser / Haas Wide)
   │
   ▼  (FX Mix: independent dry/wet)
Transparent Output Gain (32-bit float, NO master limiter/clipper; finite/NaN guard only)
   │
   ├──► CaptureRecorder (4s / 8s / 16s ring capture -> 24-bit WAV -> Win32 OLE drag-to-playlist)
   └──► UiTelemetry (atomics: peaks, RMS, grain orbs, 384-bar waveform, FFT spectrum, bass/mid/treble)
```

### Real-Time Safety Guarantees
- **Sub-ULP wrap safety**: Every ring-buffer index wraps via `wrap_buffer_pos_f64` / `wrap_buffer_pos_f32` in `src/dsp/mod.rs` to eliminate IEEE-754 `(-1e-14) % len + len == len` out-of-bounds panics.
- **Lock-free FX graph**: UI edits FX slots via `RackBridge`; the audio thread atomically pulls snapshots via `ArcSwap` and drains retired allocations on the UI thread (`drain_garbage()`).
- **No master limiter**: Final output is completely transparent 32-bit float with `CLIP` metering flag at `>= 1.0`. Internal feedback loops in `cloud.rs` and `post.rs` keep bounded safety limiters for runaway protection only.
- **Win32 Keyboard Focus**: `AspectEditor` (`src/ui/editor.rs`) subclasses/hooks the child `HWND` via `raw_window_handle()` and calls `SetFocus(child_hwnd)` whenever `egui_ctx.wants_keyboard_input()` is `true`, restoring host focus when finished so FL Studio does not swallow typing in search or preset save fields.

---

## 2. granos Design System & Visual Rules (v14)

Every UI edit **MUST** obey all rules below.

### 2.1 Window Geometry, Aspect Ratio & Spacing Budget
- **Plugin & brand name**: **`granos`** (`OfvGrain::NAME = "granos"`, bundle `granos.vst3` / `grano` cleaned automatically via `bundler.toml` & `xtask`). Clicking **`granos`** (`InstrumentSerif-Italic`) in the top-left header opens the compact centered Bayer-bordered Settings modal (`src/ui/settings_modal.rs`) with Language (**English / Español**), **Reduce Animations** toggle, and a **reverse-relief (debossed) metallic `made by ofv` engraving** directly on the modal surface (no gray box behind it).
- **DAW & Ableton Live compatibility**: Physical HiDPI pixel scaling on `queue.resize`, verified across `44.1 / 48 / 96 / 192 kHz` and variable buffer sizes (`0..1024`), plus real Win32 VST3 COM Factory load/scan/unload verification.
- **Canonical base size**: `1120 × 840` (`4:3` strictly locked aspect ratio).
- **Default scale, theme, language & motion**: `125%` (`1400 × 1050`), **Light mode (`ui_dark = false`)**, **English (`UiLang::En`)**, and **animations enabled (`reduce_motion = false`)**, all persisted automatically in `%APPDATA%\OFV Audio\ofv_grain\prefs.json` (backward-compatible with legacy JSON).
- **Host FPS hygiene**: OpenGL `vsync: false` inside the embedded child HWND (Windows DWM already composites tear-free; avoiding double-VSync lock prevents FL Studio UI throttling), adaptive repaint cadence (`16 ms` interacting/audio, `33 ms` idle), cached `configure_visuals`, batched `Mesh::default()` primitives, cached `2×2` repeating checkerboard quad, and `440 × 330` throttled background rendering.
- **Uniform proportional scaling**: Every margin, font, knob, cell size, and card scales together by `s = min(w/1120, h/840)`.
- **Outer margin**: `OUTER_MARGIN = 22.0` (`1076 × 796` inner stage budget).
- **Exact vertical budget (`796.0 * s`)**:
  - Header: `30` + gap `10`
  - Timeline: `128` + gap `10`
  - Engine Controls: `114` + gap `14` (`eng_inner = 90`, guaranteeing zero vertical overflow for Sync/Scale and Grain Shape)
  - Morph Ribbon: `26` + gap `10`
  - FX Card Chain: `288` + gap `12`
  - Master Mix & Output / Output Meter: `100` + gap `10`
  - Capture Bar: `34`

### 2.2 100% Square-Pixel Bayer 4×4 Rule
- **STRICT**: Every single dither pixel in the entire plugin must be an exact `1:1` square on a consistent grid (`Nearest` filtering).
- **FORBIDDEN**: Stretching small dither textures across wide/tall rects, elongated rectangular checkerboard bricks, or zooming pre-baked PNG glow masks.
- **Approved square-pixel primitives (`src/ui/surface.rs`)**:
  - `DitherSurfacePainter::paint_surface`: 8-cell 9-slice Bayer feathering for floating panels using integer-snapped geometry and an unfeathered `Mesh::default()` solid core (zero AA shrink seam before the Bayer border!).
  - `DitherSurfacePainter::paint_pill_surface`: 4-cell 9-slice Bayer feathering for borderless pills and buttons (zero top-row zipper dots, zero inner seam!).
  - `DitherSurfacePainter::paint_square_checkerboard`: single-quad repeating `2×2` `Nearest` checkerboard for Databend's empty background.
  - `paint_proximity_knob_dither`: batched `Mesh` crisp `(1.5 * s).round().max(2.0)` world-grid-aligned Bayer 4×4 effect split cleanly into **interior halftone** (`dist <= inner_r`) and **subtle soft outer glow** (`alpha <= 76`, `dist >= outer_start`) with a clean gap preserving the razor-sharp knob arc track and **circular handle dot**.
  - `paint_square_radial_dither`: batched `Mesh` world-grid-aligned radial Bayer bloom for active accents.
  - `paint_square_h_dither_fade`: batched `Mesh` world-grid-aligned horizontal Bayer dissolve (solid left → transparent right) for both the top Hover Info Strip and Preset Browser rows.
- **Dynamic square-pixel textures**:
  - `WaveformVisual` (`src/ui/waveform.rs`) sizes dynamically from `inner.size() / cell`, adds real-time knob-style cursor proximity halftone illumination, subtle active shimmer, and a **world-grid-aligned dynamic Quantic playhead jitter cloud** (pixels materialize in place — never slide). Skips GPU uploads while frozen & unhovered.
  - `MorphVisual` (`src/ui/widgets.rs`) sizes dynamically from `ribbon_rect.size() / cell`.
  - `MeterVisual` (`src/ui/widgets.rs`) renders both L/R channels using the exact same `BAYER_4X4` algorithm in 2 cached textured quads (solid RMS core, halftone peak gradient, trailing Bayer aura).
  - `ofv_spectral_paint_canvas` draws its empty background checkerboard via `paint_square_checkerboard` and batches active cells into 1 `Mesh`.
  - `ofv_furnace_curve_preview`, `ofv_shaper_curve_editor`, and `paint_bayer_curve_fill` batch all dither cells into single `Mesh` submissions.

### 2.3 Border Discipline
- **Hard 1px borders are allowed ONLY on**:
  1. The Engine Selector buttons (`CLOUD | QUANTIC | STRETCH`) in the header.
  2. The bottom Capture & Drag-to-Playlist bar (`REC`, `4s/8s/16s`, capture track, `DRAG TO PLAYLIST`, `DIR`, `x`).
- Every other panel, card, pill, dropdown, and modal dissolves cleanly into the live Bayer background using `paint_surface` / `paint_pill_surface` or sits recessed inside `palette.well_fill`.

### 2.4 High-Res Split Knob Dither & Outer Glow
- Knobs (`KNOB_DIAMETER = 34`, `KNOB_SLOT_W = 54`, `KNOB_SLOT_H = 56`) have a **clean solid circular dial body** at rest (no baked static dots).
- Moving the mouse within `76 * s` (or dragging) generates a high-res (`1 px` / `2 px`) world-grid-aligned square-pixel Bayer 4×4 halftone **strictly inside** the dial face plus a distinct softer radial dithered **outer glow** beyond the arc ring, leaving the knob's track & value arc razor sharp.

### 2.4b Dedicated 4-Dot FX Card Reorder Grip
- FX rack cards (`src/ui/rack_ui.rs`) reorder **only** from the dedicated 4-square grip handle (`18 × 18 * s`) next to the effect name, using `Sense::drag()` with `u64` temp storage keyed by stable `slot.id` and `ScrollArea::drag_to_scroll(false)`. The card body itself uses `Sense::hover()`.

### 2.5 Dynamic Animated Engine Deck
- Constant horizontal knob spacing across all engines: `ENGINE_KNOB_GAP = 9.0`.
- Engine panel width smoothly animates (`ctx.animate_value_with_time`, `0.22s`) centered horizontally over the live animated background:
  - `Cloud`: `1013 * s` (10 knobs: `Grains` + `Size` directly coupled, independent of legacy `density`, + Sync/Scale + Grain Shape)
  - `Quantic`: `915 * s` (10 knobs + Grain Shape)
  - `Stretch`: `523 * s` (8 knobs)
- Sub-groups inside `eng_inner` (`90 * s` tall) use explicit vertically centered child rects (`KNOB_SLOT_H = 56`, Sync/Scale column = `74`, Grain Shape = `74` with `48` canvas) so nothing ever overflows.

### 2.6 Hover Info Strip & Preset Browser
- **Header Hover Info Strip**: Recessed `well_fill` backdrop with the high-res square-pixel `paint_square_h_dither_fade` Bayer 4×4 accent dissolve on the left half, a crisp `3px` left accent bar, `text_primary` uppercase `TITLE`, `·`, and `text_secondary` description so every letter stays effortlessly legible.
- **Preset Browser (`src/ui/preset_browser.rs`)**: Composed of **3 floating Bayer-feathered panels** (Top Header, Left Filter Sidebar, Right Preset List) separated by `12 * s` breathing gutters over a soft translucent scrim so the animated Bayer background glows between panels. Active filter pills use `paint_pill_surface`; hovered/current rows use `paint_square_h_dither_fade`.

### 2.7 Color Architecture & Theme Modes
- **Dark Mode** (3-level cool charcoal-slate):
  - `bg_base`: `[8, 10, 15]` (live procedural Bayer canvas)
  - `surface_fill` / `card_bg`: `(27, 33, 45, 224)` (elevated floating panels)
  - `well_fill`: `(13, 17, 24, 228)` (recessed controls, info strip, meters, canvas wells)
- **Light Mode**: Soft slate canvas `[232, 236, 243]` with crisp white-tinted floating surfaces `(244, 247, 252, 204)` and recessed wells `(224, 229, 238, 188)`.
- **Engine Accents**: `CLOUD` = Blue (`[82, 156, 248]`), `QUANTIC` = Purple (`[174, 112, 248]`), `STRETCH` = Crimson (`[238, 86, 98]`).
- **Master Strip**: All 3 knobs (`Grain Mix`, `FX Mix`, `Output`) use the active engine's `accent` color.
- **FX Card Color**: Continuous desaturation driven by `MIX` (`0%` = neutral monochrome gray, `100%` = full FX accent hue).
- **Zero-FX start**: Plugin initializes with 0 FX cards in the chain.

### 2.8 Typography
- `InstrumentSerif-Italic` (`font_brand`): **exclusively** for the `granos` logo mark and the debossed metallic `made by ofv` signature inside Settings.
- `JetBrains Mono` (`Medium` & `Regular`): **all** other text across the plugin (buttons, section headers, knob labels, tabular readouts, descriptions, preset browser).

### 2.9 Copyright-Free Naming Policy
- Zero third-party plugin, brand, or company names anywhere in source code, UI strings, preset names, descriptions, or documentation.

---

## 3. Repository Map & Maintenance Guide

| File | Responsibility |
|---|---|
| `src/lib.rs` | `nih-plug` plugin descriptor, process loop, engine morphing, FX chain routing, transparent master output, VST3/CLAP exports |
| `src/params.rs` | All host-automatable parameters, defaults (`P.Spray = 0`, `Scale = Oct`, `Stretch wide capture = on`), `EngineMode`, `GrainEnvPreset`, `ui_dark` |
| `src/presets.rs` | 52 categorized full-state factory presets (`PresetPurpose`, `PresetInstrument`) + full-state snapshot capture/apply |
| `src/fx_presets.rs` | 35 per-FX factory presets (5+ per `FxKind`) |
| `src/telemetry.rs` | Lock-free atomic telemetry bridge (`WAVEFORM_BARS = 384`, `SPECTRUM_BINS`, grain orbs, peaks/RMS, energy bands) |
| `src/dsp/mod.rs` | Shared DSP helpers: `wrap_buffer_pos_f64`, `wrap_buffer_pos_f32`, grain envelope math |
| `src/dsp/buffer.rs` | 12s `StereoRingBuffer`, Hermite interpolation, 64-sample waveform peak updates |
| `src/dsp/cloud.rs` | 0-ms multi-grain Cloud engine (up to 16 voices, scale quantizer, feedback) |
| `src/dsp/quantic.rs` | 0-ms parked/scrubbable Quantic engine (independent playhead) |
| `src/dsp/stretch.rs` | `N=16384` FFT spectral freeze/stretch wash engine with wide capture |
| `src/dsp/rack.rs` | `RackEngine`, `RackBridge`, `ArcSwap` hot-swap, JSON serialization |
| `src/dsp/databend.rs` | 12-band × 24-col spectral paint matrix, telecom codec, packet loss, decimation, crush, bitrot, pitch |
| `src/dsp/post.rs` | Furnace waveshaper, Shaper curve modulator, FDN Reverb, Tape Delay, Grain Delay, Mod/Space |
| `src/dsp/recorder.rs` | `CaptureRecorder` ring buffer & 24-bit WAV writer |
| `src/ui/mod.rs` | Root `draw_ui`, layout budget, header/hover strip, dynamic animated engine deck, master strip, UI layout tests |
| `src/ui/editor.rs` | `AspectEditor` (`nih-plug` `Editor` impl), 4:3 uniform scaling, persisted scale, Win32 keyboard focus hook |
| `src/ui/theme.rs` | Layout tokens (`ENGINE_KNOB_GAP`, `KNOB_*`, `OUTER_MARGIN`), Dark/Light palettes, fonts, hover-hint store |
| `src/ui/surface.rs` | 100% square-pixel Bayer 4×4 surface/pill/proximity/radial/h-fade engine |
| `src/ui/dither_bg.rs` | `560 × 420` procedural audio-reactive Bayer 4×4 background with zone colors & water ripples |
| `src/ui/waveform.rs` | Dynamic `1:1` square-pixel Bayer 4×4 waveform/spectrum scrubber & grain orb overlay |
| `src/ui/widgets.rs` | Solid knobs + real-time proximity dither, Bayer-feathered pills/freeze, dynamic `MorphVisual`, Grain Shape editor, Databend canvas, Furnace/Shaper editors, horizontal dBFS meter, capture bar, 4:3 resize handles |
| `src/ui/rack_ui.rs` | Unlimited horizontal FX card chain, `drag_to_scroll(false)`, stable `slot.id` drag-to-reorder + `compute_reorder_target`, per-FX preset bar, explicit `MIX` saturation control |
| `src/ui/preset_browser.rs` | 3 floating Bayer-feathered panels, live search, filters, inline user save, square-pixel hover fade |
| `src/ui/i18n.rs` | EN/ES localization helpers (`UiLang`, `tr`, `tr_ctx`, `purpose_label`, `instrument_label`) and `anim_time` / `is_reduce_motion` |
| `src/ui/settings_modal.rs` | Compact centered Bayer-bordered Settings modal (EN/ES language, Reduce Animations, debossed metallic `made by ofv` engraving) |
| `src/ui/user_store.rs` | JSON persistence (`%APPDATA%\OFV Audio\ofv_grain\prefs.json` for scale/theme/lang/reduce_motion, `fx_presets/*.json`, `full_presets.json`) |
| `src/ui/drag_drop.rs` | Win32 OLE file drag-to-playlist for captured 24-bit WAVs |

### Build, Test & Deploy
- Tests: `cargo test --lib --offline`
- Bundle + install to `C:\Program Files\Common Files\VST3\granos.vst3`: `cargo xtask deploy`
- Binary verification: confirm `InitDll`, `ExitDll`, `GetPluginFactory` exports and zero MinGW runtime DLL imports via `objdump -p`.
