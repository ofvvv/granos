<div align="center">

# granos by ofv

**Procesador granular en tiempo real con latencia cero, estiramiento espectral y rack modular de efectos.**

![Versión](https://img.shields.io/badge/version-0.3.1-529cf8?style=flat-square)
![Formatos](https://img.shields.io/badge/formats-VST3%20%7C%20CLAP-ae70f8?style=flat-square)
![Latencia](https://img.shields.io/badge/latency-0.0%20ms-38b484?style=flat-square)
![Plataformas](https://img.shields.io/badge/platforms-Windows%20x64%20%7C%20macOS%20ARM64-ee5662?style=flat-square)
![Hecho con Rust](https://img.shields.io/badge/built%20with-Rust-222?style=flat-square)

**[Descargas (Windows y macOS)](https://github.com/ofvvv/granos/releases/tag/v0.3.1)** · **[Manual de usuario](MANUAL.es.md)** · **[Capturas](#capturas)**

[English](README.md) · **Español**

</div>

---

**granos by ofv** transforma cualquier audio de entrada — voces, acordes, baterías, guitarras o mezclas completas — en texturas evolutivas, cortes rítmicos, atmósferas infinitas y diseño sonoro experimental en tiempo real.

Los tres motores funcionan con **latencia cero reportada**, se pueden **congelar de forma independiente** y se mezclan suavemente entre sí. Todo pasa por una cadena ilimitada de 12 efectos apilables, con macros, automatización y un grabador integrado de hasta **5 minutos** listo para arrastrar de vuelta a tu proyecto.

---

## Capturas

<p align="center">
  <img src="docs/screenshots/cloud-light.png" alt="granos by ofv — Motor Cloud en modo claro con Furnace Erosion, bloques unidos en Glitcher y Dynamics" width="49%" />
  <img src="docs/screenshots/morph-dark.png" alt="granos by ofv — Modo oscuro con Morph triple, logo dinámico, Delay, Grain Delay y Spacer" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/stretch-dark.png" alt="granos by ofv — Motor Stretch en modo oscuro con Vocoder, Resonator y Morph" width="49%" />
  <img src="docs/screenshots/preset-browser.png" alt="granos by ofv — Navegador de presets integrado a pantalla completa con búsqueda, filtros y favoritos" width="49%" />
</p>

---

## Qué puedes crear

- **Nubes granulares y colas brillantes** — Genera hasta 64 granos estéreo con sincronización al tempo, afinación por escalas (octavas, quintas, etc.), reproducción en reversa y feedback.
- **Cortes glitch y cabezal fijo** — Fija la reproducción en un punto exacto del audio, arrástrala manualmente o muévela hacia adelante y atrás con imán en velocidades musicales (`HOLD`, `±0.25×`, `±0.5×`, `±1.0×`, `±1.5×`, `±2.0×`).
- **Drones ambientales y lavados espectrales infinitos** — Captura hasta **5 minutos** de audio, define un loop con las marcas `S`/`E`, difumina frecuencias, añade shimmer armónico y congela cualquier instante indefinidamente.
- **Híbridos entre los 3 motores** — Mezcla **Cloud**, **Quantic** y **Stretch** al mismo tiempo usando el **triángulo Morph** para que las tres texturas suenen y se fundan de forma continua.
- **Cadenas de efectos profundas** — Apila tantos de los **12 efectos modulares** como quieras y en el orden que prefieras. Cada tarjeta inicia al `100%` wet al añadirla y tiene su propio mix, pantalla en vivo, presets, botón de duplicar y un EQ de 5 bandas integrado. Al desactivar el rack, las tarjetas pasan a escala de grises con una sutil distorsión por calor manteniendo el botón siempre accesible.
- **Resampling instantáneo** — Pulsa **REC** abajo, graba hasta **5:00** con una forma de onda que se expande y ajusta su altura automáticamente, y arrastra el archivo WAV 24-bit directo a tu sesión.

---

## Inicio rápido (60 segundos)

1. **Carga `granos`** en cualquier pista de audio, instrumento o bus y dale play.
2. **Elige un preset** en la barra superior (134 presets de fábrica para pads, leads, baterías, voces y bajos) o mueve el **triángulo Morph** para mezclar los tres motores.
3. **Pulsa `+` en la cadena de FX** para añadir distorsión, glitch, reverb, delay, vocoder, filtros o dinámica. Arrastra el agarre de 4 puntos de cualquier tarjeta para reordenarla.
4. **Pulsa `REC`** abajo cuando escuches una textura que te guste y arrastra el WAV exportado directo a tu pista.

Para ver cada motor, efecto, ruta de modulación y atajo con calma, consulta el **[Manual de usuario (MANUAL.es.md)](MANUAL.es.md)**.

---

## Características principales

- **3 motores en paralelo con latencia cero**: `Cloud`, `Quantic` y `Stretch` — cada uno con **Freeze** independiente, control de volumen propio y forma de grano independiente (`Cloud` y `Quantic`).
- **12 efectos modulares apilables**:
  - **Databend** — Rejilla pintable de bandas espectrales, filtro de telecomunicaciones, pérdida de paquetes, decimación, bitcrush y corrupción de tono.
  - **Furnace** — 14 modos de saturación y distorsión multibanda (tubo, cinta, fuzz, wavefold, phase warp, clipping, más **Erosion Sine y Erosion Noise** con frecuencia arrastrable en el gráfico).
  - **Glitcher** — 11 modos multibanda sincronizados al tempo (half-time por defecto, reversa, tape stop, stretch, pitch down, bloques unidos multi-paso arrastrando y curva editable de 16 puntos).
  - **Reverb** — Tanque estéreo amplio con shimmer de tono, modulación, amortiguación y pre-delay.
  - **Delay** — Delay estéreo / ping-pong sincronizado al tempo o en Hz, con wow, amortiguación y ducking.
  - **Grain Delay** — Ecos granulares con cambio de tono, dispersión y reversa.
  - **Spacer** — Chorus, ensemble, flanger, phaser y ensanchador estéreo.
  - **Vocoder** — Modos espectral, whisper y self-robot (8–40 bandas) con ruteo externo de sidechain/MIDI (`MOD` / `CAR`).
  - **Resonator** — Dispersor de fase multietapa combinado con un banco resonador modal/acorde afinado.
  - **Morph** — Filtros LP/BP/HP, formantes vocales, pico dual y comb-notch con seguidor de envolvente y LFO sincronizado.
  - **Dynamics** — Compresión multibanda ascendente/descendente de 3 bandas, **Opto** óptico cálido, glue y control de transitorios con umbrales interactivos Low/Mid/High.
  - **Shifter** — Transposición preservando formantes, afinación cuantizada, modo robot, frequency shifter y ring modulator.
- **Modulación y macros**: 4 macros (`M1–M4`) asignables arrastrando (`Alt+Arrastrar` / `Alt+Clic`), anillos bipolares de profundidad y menú de clic derecho (`Copiar`, `Pegar`, `Reset`, `Escribir`, `Aleatorio`).
- **134 presets de fábrica + 309 presets de FX**: Navegador integrado a pantalla completa con búsqueda, filtros, guardado de presets propios y favoritos persistentes.
- **Sección Master y flujo ágil**: `Grain Mix` y `FX Mix` independientes, soft clipper, ganancia de salida transparente (sin limitador forzado), oversampling `1x / 2x / 4x`, botones bypass, medidor pico/RMS en dBFS, botón `INIT` y **Undo / Redo** completo (`Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z`).
- **Interfaz clara y bilingüe**: Temas claro y oscuro, estética retro limpia, idioma **English / Español**, opción para reducir animaciones, actualización automática desde GitHub (desactivable en Configuración) y ventana 4:3 escalable (`85% – 150%`).

---

## Instalación

### Windows (x64)
1. Descarga **`granos-by-ofv-v0.3.1-windows-x64-installer.exe`** desde la [Release v0.3.1](https://github.com/ofvvv/granos/releases/tag/v0.3.1).
2. Cierra tu DAW y ejecuta el instalador. Instala automáticamente:
   - `C:\Program Files\Common Files\VST3\granos.vst3`
   - `C:\Program Files\Common Files\CLAP\granos.clap`
3. Vuelve a escanear plugins en tu DAW.

### macOS (Apple Silicon / ARM64)
1. Descarga **`granos-by-ofv-v0.3.1-macos-arm64.pkg`** desde la [Release v0.3.1](https://github.com/ofvvv/granos/releases/tag/v0.3.1).
2. Al abrirlo por primera vez, si macOS muestra un aviso de seguridad (el paquete usa firma ad-hoc), haz **clic derecho → Abrir** (o ve a **Ajustes del Sistema → Privacidad y Seguridad → Abrir de todos modos**).
3. El instalador coloca:
   - `/Library/Audio/Plug-Ins/VST3/granos.vst3`
   - `/Library/Audio/Plug-Ins/CLAP/granos.clap`
4. Los atributos de cuarentena se eliminan automáticamente durante la instalación. Vuelve a escanear plugins en tu DAW.

---

## Compilar desde código fuente

Requiere **Rust stable**:

```bash
# Ejecutar tests unitarios
cargo test --lib

# Generar bundles release VST3 y CLAP
cargo xtask bundle ofv_grain --release

# Windows: compilar e instalar en Program Files\Common Files\VST3
cargo xtask deploy

# macOS ARM64: compilar, firmar, verificar y empaquetar .pkg
bash packaging/macos/build_installer.sh
```

Los plugins compilados aparecen en `target/bundled/granos.vst3` y `target/bundled/granos.clap`.

---

## Aviso (Disclaimer)

El código fuente de **granos by ofv** no fue escrito manualmente por el autor, sino **desarrollado con asistencia de IA**. La dirección creativa, las decisiones de diseño, las ideas de funciones, la curación y las pruebas reales fueron realizadas por **ofv**.

El proyecto se comparte de forma abierta "tal cual"; se recomienda guardar copia de seguridad de tus proyectos antes de probar nuevas compilaciones y reportar cualquier error o sugerencia en GitHub Issues.

---

## Licencia

Bajo licencia **GPL-3.0-or-later**. Creado por **ofv**.
