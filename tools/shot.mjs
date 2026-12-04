// Prueba de humo: sirve la carpeta, abre Chromium headless, juega con window.lab
// y guarda capturas en shots/. Sale con código != 0 si algo falla.
// Uso: node tools/shot.mjs [url]
import { chromium } from 'playwright-core';
import http from 'http';
import fs from 'fs';
import path from 'path';

const ROOT = path.resolve('web');
const REMOTE = process.argv.find((a) => a.startsWith('http'));
const OUT = path.resolve('shots');
fs.mkdirSync(OUT, { recursive: true });
const mime = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' };
const srv = http.createServer((q, r) => {
  let f = path.join(ROOT, decodeURIComponent(q.url.split('?')[0]));
  if (f.endsWith(path.sep)) f = path.join(f, 'index.html');
  fs.readFile(f, (e, d) => {
    if (e) { r.writeHead(404); r.end(); return; }
    r.writeHead(200, { 'Content-Type': mime[path.extname(f)] || 'application/octet-stream' }); r.end(d);
  });
}).listen(8770);
const URL0 = REMOTE || 'http://localhost:8770/';

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || '/root/.hermes/tools/chromium-1248/chrome-linux64/chrome',
  args: ['--no-sandbox'],
});
const errors = [];
let failed = 0;
const check = (name, ok, extra = '') => { console.log(`${ok ? 'OK  ' : 'FAIL'} ${name} ${extra}`); if (!ok) failed++; };

async function open(viewport, extra = '') {
  const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${URL0}?capture&seed=777${extra}`, { waitUntil: 'load' });
  await page.waitForFunction('window.lab && window.lab.ready', null, { timeout: 30000 });
  return page;
}
const shot = (page, name) => page.screenshot({ path: path.join(OUT, name + '.png') });
const ev = (page, fn, arg) => page.evaluate(fn, arg);

const page = await open({ width: 1280, height: 720 });
let s = await ev(page, () => lab.step(40));
check('arranca y cae al suelo', s.ground === 1, JSON.stringify(s.p.map((n) => +n.toFixed(2))));
const perf = await ev(page, () => { const t = performance.now(); for (let i = 0; i < 10; i++) lab.step(1); return (performance.now() - t) / 10; });
check('rendimiento (1 hilo)', perf < 200, `${perf.toFixed(1)} ms/fotograma a ${s.W}x${s.H}`);
await shot(page, '0_inicio');

const p0 = s.p;
s = await ev(page, () => lab.step(60, { mz: 1 }));
const d = Math.hypot(s.p[0] - p0[0], s.p[2] - p0[2]);
check('camina', d > 2, `${d.toFixed(2)} bloques`);
await shot(page, '1_caminar');

// mirar abajo y romper
s = await ev(page, () => { lab.step(30); lab.look(0, 300); return lab.step(2); });
check('apunta a un bloque', s.tgt === 1, JSON.stringify(s.t));
const before = await ev(page, (t) => lab.ex.get(...t), s.t);
const t1 = s.t;
s = await ev(page, () => lab.step(1, { act: 1 }));
const after = await ev(page, (t) => lab.ex.get(...t), t1);
check('rompe', before !== 0 && after === 0, `${before} -> ${after}`);
await shot(page, '2_romper');

// poner ladrillo
s = await ev(page, () => { lab.sel(8); return lab.step(2); });
const cnt = () => ev(page, () => { const [px, , pz] = lab.state().p.map(Math.floor); let n = 0; for (let x = px - 8; x <= px + 8; x++) for (let z = pz - 8; z <= pz + 8; z++) for (let y = 0; y < 64; y++) if (lab.ex.get(x, y, z) === 8) n++; return n; });
const n0 = await cnt();
await ev(page, () => lab.step(1, { act: 2 }));
const n1 = await cnt();
check('pone ladrillo', n1 === n0 + 1, `${n0} -> ${n1}`);

// despejar una zona, construir un muro con los 8 bloques y mirarlo
await ev(page, () => {
  const [x, y, z] = lab.state().p.map(Math.floor);
  for (let dx = -1; dx < 8; dx++) for (let dz = -5; dz < 6; dz++) for (let dy = 0; dy < 12; dy++) lab.ex.set(x + dx, y + dy, z + dz, 0);
  for (let dx = -1; dx < 8; dx++) for (let dz = -5; dz < 6; dz++) lab.ex.set(x + dx, y - 1, z + dz, 1);
  for (let i = 0; i < 5; i++) for (let b = 1; b <= 9; b++) lab.ex.set(x + 6, y + i, z + b - 5, b);
  lab.ex.teleport(x + 0.5, y, z + 0.5, Math.PI / 2, 0.2);
  lab.step(3);
});
await shot(page, '3_bloques');

// panorámica
await ev(page, () => { lab.ex.teleport(60, 58, 60, 0.8, -0.45); lab.step(1); });
await shot(page, '4_panoramica');

// agua: buscar una orilla y mirar al mar
await ev(page, () => { lab.ex.teleport(128.5, 34, 8, Math.PI, -0.25); lab.step(1); });
await shot(page, '5_agua');
await ev(page, () => {
  // primera columna de tierra firme yendo hacia el borde norte
  let z = 64; const top = (x, z) => { for (let y = 63; y >= 0; y--) if (lab.ex.collide(x + 0.5, y, z + 0.5) === 0 && lab.ex.get(x, y - 1, z) && lab.ex.get(x, y - 1, z) !== 10) return y; return -1; };
  for (z = 60; z > 0; z--) if (lab.ex.get(128, 20, z) === 10) break;
  const zz = z + 4, y = top(128, zz);
  lab.ex.teleport(128.5, y + 2, zz + 0.5, Math.PI, -0.3); lab.step(1);
});
await shot(page, '6_costa');

// modo normal con hilos: debe mostrar imágenes y subir/bajar resolución solo
const pw = await browser.newPage({ viewport: { width: 1280, height: 720 } });
pw.on('pageerror', (e) => errors.push(String(e)));
await pw.goto(`${URL0}?seed=777`, { waitUntil: 'load' });
await pw.waitForFunction('window.lab && window.lab.state().shown > 20', null, { timeout: 60000 });
await new Promise((r) => setTimeout(r, 3000));
const ws = await ev(pw, () => lab.state());
check('hilos de render', ws.threads >= 1 && ws.shown > 20, `hilos=${ws.threads} fps=${ws.fps} ${ws.W}x${ws.H} ${ws.renderMs.toFixed(0)}ms`);
await pw.evaluate(() => document.getElementById('help').style.display = 'none');
await shot(pw, '7_hilos');

// móvil vertical y horizontal
const m = await open({ width: 844, height: 390 }, '&touch');
await ev(m, () => lab.step(30));
await shot(m, '8_movil');

check('sin errores de consola', errors.length === 0, errors.join(' | '));
await browser.close();
srv.close();
process.exit(failed ? 1 : 0);
