# Bloques en Rust

Clon de Minecraft escrito en **Rust** y compilado a **WebAssembly**, con render por trazado de rayos de vóxeles en la CPU.

▶ **Jugar:** https://alexitous.github.io/bloques-rust/

Es la versión en Rust de [bloques-asm](https://github.com/alexitous/bloques-asm), que estaba escrito a mano en ensamblador wasm. Va igual de rápido y es mucho más legible y fácil de ampliar. El mundo es 4 veces más grande (256×256×64).

Todo el juego está en [`src/lib.rs`](src/lib.rs):

- **Mundo**: isla rodeada de océano, con colinas, montañas de piedra, playas y árboles
- **Física**: gravedad, salto, auto‑salto en escalones, nadar y colisiones contra los vóxeles
- **Bloques**: romper y poner 9 tipos (hierba, tierra, piedra, tronco, hojas, arena, tablas, ladrillo y cristal)
- **Texturas** de 16×16 generadas por código al arrancar
- **Trazador de rayos** (DDA de Amanatides‑Woo) píxel a píxel:
  - sombras del sol
  - oclusión ambiental suave por esquina
  - agua con olas, reflejos, refracción y fresnel
  - hojas y cristal con transparencia por texel
  - cielo con sol, nubes cúbicas que se mueven y niebla

Sin dependencias ni `wasm-bindgen`: el módulo exporta funciones `extern "C"`. `web/main.js` solo lee los controles, reparte las filas de la imagen entre varios Web Workers (cada uno con su propia instancia del wasm) y ajusta la resolución según la potencia del aparato.

## Controles

- **PC:** clic para capturar el ratón, WASD para moverse, espacio para saltar, clic izquierdo rompe, clic derecho pone, 1‑9 o la rueda eligen bloque, N crea un mundo nuevo
- **Móvil:** joystick a la izquierda, arrastra en la derecha para mirar, ⛏ rompe, ▣ pone y ⤒ salta

## Compilar y probar

```sh
rustup target add wasm32-unknown-unknown
./build.sh                    # -> web/game.wasm
cargo test --release          # test nativo: mundo, física, romper y render
npm i && node tools/shot.mjs  # prueba en Chromium headless con capturas en shots/
node tools/bench.mjs          # ms por fotograma con 1 hilo
```

GitHub Actions compila y publica la web en cada push (`.github/workflows/pages.yml`).
