// Mide el render de un fotograma (1 hilo) en Node, para comparar versiones.
import fs from 'fs';
const file = process.argv[2] || 'web/game.wasm';
const { instance } = await WebAssembly.instantiate(fs.readFileSync(file), {});
const ex = instance.exports;
ex.init(777, 320, 180);
ex.teleport(64.5, 42, 64.5, 0.6, -0.25); ex.update(0, 0, 0, 0, 0, 0, 0, 1);
for (let i = 0; i < 3; i++) ex.render(0, 1);
const t = performance.now(); const N = 20;
for (let i = 0; i < N; i++) { ex.render(0, 1); }
console.log(file, ((performance.now() - t) / N).toFixed(1), 'ms/fotograma 320x180');
