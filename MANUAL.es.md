# granos by ofv — Manual de usuario

[English](MANUAL.md) · **Español**

Bienvenido a **granos by ofv** (`v0.3.1`), un procesador granular en tiempo real, estiramiento espectral y rack modular de efectos. Esta guía explica cómo empezar rápido y aprovechar la modulación, el resampling y el diseño sonoro al máximo.

---

## 1. Flujo de señal

El audio pasa por **granos** en un orden claro y directo:

```text
Audio de entrada (L/R)
   │
   ├── Motor Cloud    (0.0 ms latencia) ──┐
   ├── Motor Quantic  (0.0 ms latencia) ──┼── Mezcla Morph ── Grain Mix (Dry / Wet)
   └── Motor Stretch  (0.0 ms latencia) ──┘
                                                  │
                                                  ▼
                                   Cadena FX modular (tarjetas ilimitadas)
                                                  │
                                                  ▼
                                         FX Mix (Dry / Wet)
                                                  │
                                                  ▼
                                   Soft Clip ── Ganancia de salida (dB)
                                                  │
                                                  ├── Salida principal (L/R)
                                                  └── Grabador en vivo (hasta 5:00 WAV)
```

Ten en cuenta que **Grain Mix** y **FX Mix** son independientes: aunque bajes **Grain Mix** a `0%`, la cadena de efectos sigue procesando la señal de entrada.

---

## 2. La barra superior

- **Logo `granos` (arriba a la izquierda)** — Haz clic para abrir **Configuración** (cambiar idioma **English / Español**, activar **Reducir animaciones** y controlar la **Actualización automática** desde GitHub).
- **Pestañas `CLOUD` / `QUANTIC` / `STRETCH`** — Haz clic para editar los controles de ese motor.
  - La **barra inferior** indica qué motor estás *viendo*.
  - El **color** indica qué motores están *sonando*: completamente gris significa `0%`, y los activos se iluminan según su porcentaje. Si dos motores vecinos suenan a la vez, sus pestañas se unen visualmente en un degradado.
- **Barra de presets (`<` / nombre / `>`)** — Cambia de preset o pulsa el nombre para abrir el **Navegador de presets**.
- **Flechas Undo / Redo** — Deshacer o rehacer cambios (`Ctrl+Z` / `Ctrl+Shift+Z` en Windows, `Cmd+Z` / `Cmd+Shift+Z` en macOS).
- **Barra de información** — Pasa el mouse sobre cualquier control para leer qué hace. Si el texto es largo, se desplaza automáticamente tras 2 segundos.
- **`INIT`** — Restablece todos los motores, Morph, cadena FX, macros y niveles a sus valores iniciales (se puede deshacer con Undo).
- **Escala (`125%`)** — Alterna el tamaño 4:3 de la ventana (`85%`, `100%`, `125%`, `150%`). Se guarda automáticamente.
- **Sol / Luna** — Cambia entre tema claro y oscuro (se guarda automáticamente).

---

## 3. Los tres motores

Los tres motores corren **en paralelo con 0.0 ms de latencia** y tienen su propio botón **Congelar (Freeze)** y buffer independiente: congelar uno nunca congela los demás.

### Cloud (Texturas de múltiples granos)
Dispara hasta **64 granos estéreo simultáneos** desde el buffer de audio en vivo. Ideal para colas brillantes, amplitud estéreo, pads densos y atmósferas evolutivas.

- **Granos (`1–64`)** — Número máximo de granos activos a la vez (se muestra como `activos / máx`).
- **Tamaño (`8–500 ms`)** — Duración de cada grano. Valores cortos suenan percusivos; largos, suaves y envolventes. Funciona tanto en modo libre (`Free`) como sincronizado (`Sync`).
- **Posición** — Punto del buffer desde donde se leen los granos. Arrastra directo sobre la forma de onda superior (mover a la derecha mueve el cabezal a la derecha).
- **Dispersión (`Spray`)** — Aleatoriza ligeramente el punto de lectura alrededor del cabezal para lograr texturas más orgánicas.
- **Tono (`Pitch`) y Escala** — Transpone en semitonos (`±24 st`) y cuantiza la dispersión de tono (`Disp.T`) a octavas, quintas, acordes o escalas.
- **Reversa** — Probabilidad de que un grano suene al revés.
- **Amplitud (`Spread`)** — Apertura estéreo entre los granos.
- **Realim. (`Fdbk`)** — Devuelve la salida de Cloud al buffer para crear colas largas y en cascada.
- **Brillo (`Tone`)** — Filtro de inclinación entre oscuro y brillante.
- **Vol** — Ajuste de volumen independiente (`-24 dB` a `+12 dB`).
- **Forma del grano** — Envolvente propia de Cloud (`Hann`, `Tukey`, `Triangle`, `Pluck`, `Swell`, `Perc`, etc.) con puntos editables.

### Quantic (Cabezal fijo y arrastre magnético)
Pensado para cortes rítmicos, sostener una vocal o nota concreta y explorar texturas con el mouse.

- **Cabezal (`Playhead`)** — Fija o arrastra manualmente el punto de lectura sobre la onda.
- **Velocidad (`Speed`)** — Controla la velocidad de avance entre `-2.0×` (reversa) y `+2.0×` (adelante). Al arrastrar tiene imán en los valores musicales (`HOLD`, `±0.25×`, `±0.5×`, `±1.0×`, `±1.5×`, `±2.0×`). Mantén **`Shift`** para moverte libremente entre ellos.
- **Tamaño y Densidad** — Duración de cada grano y qué tan rápido se disparan.
- **Jitter y Jit.Tono** — Variación aleatoria de posición y afinación.
- **Reversa / Amplitud / Brillo / Vol** — Iguales a Cloud, completamente independientes.
- **Forma del grano** — Quantic tiene su propia envolvente independiente de Cloud.

### Stretch (Estiramiento espectral y congelado)
Convierte cualquier sonido en lavados armónicos suaves y largos sin tartamudeo granular.

- **Tamaño de buffer (`12s / 30s / 60s / 2m / 5m`)** — Elige cuánto historial de audio guarda Stretch.
- **Marcadores de loop (`S` / `E`)** — Arrastra inicio y fin sobre la línea de tiempo para estirar solo la parte que te interesa.
- **Zoom y desplazamiento** — Usa la rueda del mouse (o los botones `+` / `-` / `1x`) para hacer zoom; mantén **`Shift` + arrastrar** (o clic central) para moverte lateralmente.
- **Estirar (`1.0× – 100×`)** — Cuánto se ralentiza y difumina el sonido.
- **Posición** — Punto de lectura dentro de la región `S–E`.
- **Desenf. (`Freq Blur`)** — Suaviza transitorios y funde armónicos para pads sedosos.
- **Shift / Sub-Shim** — Desplazamiento espectral y brillo de octava inferior/superior.
- **Puerta (`Gate`) / Inclin. (`Tilt`) / Ancho (`Width`) / Vol** — Limpia ruido de fondo, inclina el balance tonal, abre la imagen estéreo y regula el nivel.

---

## 4. Mezclar motores con el triángulo Morph

A la derecha de los controles del motor, el **triángulo Morph** te permite combinar **Cloud**, **Quantic** y **Stretch** al mismo tiempo:

- **Haz clic o arrastra** dentro del triángulo para mezclar los tres motores con suavidad.
- **Haz clic en una esquina** (`CLOUD`, `QUANTIC`, `STRETCH`) para saltar directo al `100%` de ese motor.
- **Haz doble clic dentro del triángulo** para centrarlo en una mezcla equilibrada `33% / 34% / 33%`.
- Pasa el mouse por encima para ver los porcentajes exactos en la barra de información superior.
- Los motores activos muestran sus propios cabezales en la forma de onda superior, apareciendo y desapareciendo suavemente.

---

## 5. La cadena de efectos modular

Pulsa **`+ AÑADIR FX`** para apilar tantos efectos como necesites en serie.

### Cómo usar las tarjetas
- **Reordenar** — Arrastra el **agarre de 4 puntos** junto al nombre del efecto hacia cualquier otra posición.
- **Desplazar** — Usa la rueda del mouse sobre la cadena para moverte horizontalmente cuando hay muchas tarjetas.
- **Mezcla (`Mix`)** — Cada efecto inicia al `100%` wet al añadirlo (`0%` = completamente seco y gris; `100%` = totalmente mojado).
- **Presets por efecto** — Cada tarjeta incluye su lista de presets y botón **`GUARDAR`**.
- **Duplicar / Eliminar** — Pulsa el icono de copiar para duplicar un efecto con todos sus ajustes, o `x` para quitarlo.
- **EQ de 5 bandas integrado** — Cada tarjeta termina con un EQ plano (pasa-altos, 3 picos, pasa-bajos). Arrastra los puntos y usa la **rueda del mouse** sobre un punto para cambiar su **Q (ancho)**.
- **Bypass** — Pulsa el interruptor **`FX`** sobre la cadena para comparar la señal con y sin efectos. Al desactivarlo, las tarjetas pasan a escala de grises con una sutil distorsión tipo onda de calor dejando libre el botón **`FX`**.
- **Automatización** — Hasta 8 ranuras exponen sus controles directamente al DAW para automatizarlos.

### Los 12 efectos

| Efecto | Qué hace |
| :--- | :--- |
| **Databend** | Pinta directamente sobre una rejilla de frecuencias 2D para cortar, alterar o crear fallos por banda. Incluye filtro de telecomunicaciones, pérdida de paquetes, decimación, bitcrush, bitrot y corrupción de tono. |
| **Furnace** | 14 modos de saturación y distorsión (tubo, cinta, fuzz, fold, phase warp, diodo, hard clip, más **Erosion Sine y Erosion Noise** con frecuencia arrastrable directamente sobre el gráfico) aplicables a `Full`, `Graves`, `Medios` o `Agudos`. |
| **Glitcher** | 11 modos rítmicos y de glitch sincronizados al tempo: half-time (por defecto), reversa, tape stop, stretch, pitch down, bombeo de volumen, panorama, ancho estéreo y filtros. Arrastra sobre 2 o más casillas para unirlas en un bloque continuo o edita la curva de 16 puntos. |
| **Reverb** | Reverb estéreo amplia con tamaño, cola, amortiguación, shimmer, modulación, pre-delay y corte grave. |
| **Delay** | Delay estéreo/ping-pong sincronizado al tempo o en **Hz**, con wow, amortiguación y ducking. |
| **Grain Delay** | Convierte los ecos en micro-granos con cambio de tono, dispersión y reversa en modo sync o **Hz**. |
| **Spacer** | Chorus, ensemble, flanger, phaser y ensanchador estéreo Haas. |
| **Vocoder** | Divide el sonido en 8–40 bandas resonantes en modos **Spectral**, **Whisper** o **Self-Robot**. Activa **`MIDI`** / sidechain y elige **`MOD`** (modulador) y **`CAR`** (portadora) entre la entrada principal o hasta 4 buses estéreo auxiliares. |
| **Resonator** | Une un dispersor de fase multietapa con un resonador de acordes de 4 voces y banco modal inarmónico. |
| **Morph** | Transforma entre pasa-bajos/pasa-banda/pasa-altos, formantes vocales, pico dual y comb-notch con seguidor de envolvente y LFO sincronizado. |
| **Dynamics** | Compresor de 3 bandas ascendente/descendente con modo **Opto** óptico cálido, glue, pegada de transitorios y controles interactivos de umbral Low/Mid/High en el gráfico. |
| **Shifter** | Transposición con formantes, afinación cromática, modo robot, frequency shifter estéreo y ring modulator. |

---

## 6. Macros y modulación

En el panel inferior izquierdo tienes 4 knobs macro (`M1–M4`) capaces de modular cualquier knob del plugin, incluidos los de las tarjetas FX.

- **Asignar arrastrando**: Mantén **`Alt`**, haz clic en un macro (`M1–M4`) y arrastra hacia cualquier knob destino.
- **Asignar haciendo clic**: Mantén **`Alt`** y haz clic en un macro para entrar en modo Learn, luego haz clic en el knob que quieras controlar. Pulsa **`Esc`** para cancelar.
- **Editar o borrar rutas**: Haz clic derecho sobre cualquier knob modulado para ajustar su profundidad bipolar, quitar una ruta o borrar todas.
- **Menú de clic derecho (cualquier knob)**: **`COPIAR`**, **`PEGAR`**, **`RESET`**, **`ESCRIBIR`** un valor exacto o **`RND`** (aleatorio).

---

## 7. Presets, favoritos y Undo/Redo

Pulsa el nombre del preset en la cabecera para transformar la interfaz en el **Navegador de presets** integrado a pantalla completa (pulsa **`<- VOLVER`** para regresar):

- **Busca** al instante por nombre o descripción.
- **Filtra** por **Motor** (`Cloud`, `Quantic`, `Stretch`), **Propósito** (Pads, Glitch, Textura, Lo-Fi, Espacio, Tono, Freeze) o **Instrumento** (Leads, Acordes, Batería, Hi-Hats, Snares, Bajos, Voces, etc.).
- **Favoritos** — Pulsa la estrella en cualquier preset de fábrica o usuario para guardarlo y filtrar por **Favoritos**.
- **Guarda los tuyos** — Pulsa **`GUARDAR ACTUAL`** para almacenar el estado completo del plugin (3 motores, Morph, cadena FX, macros y rutas de modulación).
- **Doble clic** en cualquier preset para cargarlo y cerrar el navegador al instante.

---

## 8. Grabación y exportación de audio (hasta 5:00)

La barra inferior te permite resamplear **granos** directamente al DAW sin hacer bounce:

1. Pulsa **`GRAB`** (`REC`) para empezar. La forma de onda se expande a todo lo ancho y se auto-normaliza para que incluso las texturas suaves se vean claras.
2. Pulsa **`PARAR`** (`STOP`) cuando termines (también se detiene sola al llegar a **5:00**).
3. Arrastra el botón de la derecha directo al playlist/timeline de tu DAW para soltar un archivo **WAV estéreo 24-bit** con fades suaves de 10 ms.
4. Pulsa **`DIR`** para abrir la carpeta donde se guardan tus capturas.
5. Usa **`1x / 2x / 4x`** abajo a la derecha para ajustar el oversampling global.

---

## 9. Sección Master

- **Medidor de salida (dBFS)** — Lectura estéreo en vivo de pico y RMS con marcas de retención y alerta `CLIP` a `0 dBFS`.
- **Mezcla Granular (`Grain Mix`)** — Combina la entrada limpia con la salida de los 3 motores.
- **Mezcla FX (`FX Mix`)** — Mezcla seco/mojado sobre toda la cadena de efectos.
- **Soft Clip** — Saturación suave opcional al final de la señal.
- **Salida (`Output`)** — Ganancia final transparente (`-24 dB` a `+12 dB`), sin limitador oculto.
- **Botón `ON` / `BYP`** — Bypass general del plugin.

---

## 10. Atajos de teclado y mouse

| Acción | Gesto |
| :--- | :--- |
| Reiniciar un knob al valor inicial | **Doble clic sobre el dial** o **`Ctrl+Clic`** (`Cmd+Clic` en macOS) |
| Escribir un valor exacto | **Doble clic sobre el texto o número** debajo del knob |
| Ajuste fino de precisión | **`Shift` + Arrastrar** (desactiva los imanes de Pitch y Speed) |
| Ajuste pequeño | **Rueda del mouse** sobre cualquier knob |
| Cambiar Q (ancho) de una banda EQ | **Rueda del mouse** sobre un punto del EQ |
| Asignar modulación de macro | **`Alt` + Arrastrar** o **`Alt` + Clic** desde `M1–M4` a otro knob |
| Menú del knob | **Clic derecho** (`COPIAR / PEG / RESET / ESCRIBIR / RND` + rutas) |
| Reordenar tarjeta FX | Arrastrar el **agarre de 4 puntos** junto al nombre |
| Desplazar cadena FX horizontalmente | **Rueda del mouse** sobre el rack FX |
| Zoom / desplazamiento en Stretch | **Rueda del mouse** (zoom) · **`Shift` + Arrastrar** (mover vista) |
| Deshacer (Undo) | **`Ctrl+Z`** (`Cmd+Z` en macOS) |
| Rehacer (Redo) | **`Ctrl+Shift+Z`** o **`Ctrl+Y`** (`Cmd+Shift+Z` en macOS) |
| Cancelar modo Learn | **`Esc`** |
