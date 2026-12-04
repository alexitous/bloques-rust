// Anfitrión: carga game.wasm, le pasa la entrada, reparte el render entre
// varios hilos y copia la imagen al canvas. Toda la lógica del juego y el
// render están en src/lib.rs (Rust compilado a WebAssembly).
const qs = new URLSearchParams(location.search);
const mobile = matchMedia('(pointer: coarse)').matches || qs.has('touch');
if (mobile) document.body.classList.add('mobile');
const capture = qs.has('capture');

const cvs = document.getElementById('c');
const ctx = cvs.getContext('2d');
const hud = document.getElementById('hud');
const help = document.getElementById('help');

const mod = await WebAssembly.compile(await (await fetch('game.wasm')).arrayBuffer());
const ex = (await WebAssembly.instantiate(mod, {})).exports;

// --- resolución adaptativa
const LEVELS = [90, 108, 126, 144, 162, 180, 198, 216, 240, 270, 300, 330, 360];
const fixedH = +qs.get('h') || 0;
let level = LEVELS.indexOf(mobile ? 144 : 180);
let W = 320, H = 180, out, img;
function fit() {
  H = fixedH || LEVELS[level];
  W = Math.round(H * innerWidth / innerHeight);
  if (W > 640) { H = Math.round(H * 640 / W); W = 640; }
  W = Math.max(120, W);
  ex.resize(W, H);
  cvs.width = W; cvs.height = H;
  out = new Uint8ClampedArray(W * H * 4);
  img = new ImageData(out, W, H);
}
let seed = +qs.get('seed') || (Math.random() * 1e9) | 0;
ex.init(seed, W, H);
fit();
addEventListener('resize', fit);

// --- hilos de render
const nThreads = qs.has('threads') ? +qs.get('threads') : capture ? 0 : Math.min(8, Math.max(1, (navigator.hardwareConcurrency || 4) - 1));
const workers = [];
let pendingEdits = [], busy = 0, frameId = 0, tDispatch = 0, renderMs = 0;
if (nThreads > 0) {
  try {
    await Promise.all(Array.from({ length: nThreads }, () => new Promise((res, rej) => {
      const w = new Worker('worker.js');
      w.onmessage = (e) => { if (e.data.type === 'ready') { w.onmessage = onRows; res(); } };
      w.onerror = rej;
      w.postMessage({ type: 'init', mod, seed, W, H });
      workers.push(w);
    })));
  } catch (e) { console.warn('sin hilos', e); workers.length = 0; }
}
function onRows({ data: m }) {
  if (m.id === frameId && m.W === W && m.H === H) {
    const rw = W * 4, rows = m.data.length / rw;
    for (let i = 0; i < rows; i++) { const y = m.y0 + i * m.step; out.set(m.data.subarray(i * rw, i * rw + rw), y * rw); }
  }
  if (--busy === 0) {
    ctx.putImageData(img, 0, 0);
    frameDone(performance.now() - tDispatch);
  }
}
function dispatch() {
  frameId++; busy = workers.length; tDispatch = performance.now();
  const cam = [ex.px(), ex.py(), ex.pz(), ex.yaw(), ex.pitch(), ex.time(),
    ex.tgt(), ex.tx(), ex.ty(), ex.tz()];
  const edits = pendingEdits; pendingEdits = [];
  workers.forEach((w, k) => w.postMessage({ type: 'frame', id: frameId, W, H, y0: k, step: workers.length, cam, edits }));
}

// --- ajuste de calidad según lo que tarda cada imagen
let adaptT = 0, adaptN = 0, adaptSum = 0, shown = 0;
function frameDone(ms) {
  shown++;
  renderMs = renderMs * 0.85 + ms * 0.15;
  if (fixedH || capture) return;
  adaptSum += ms; adaptN++;
  const now = performance.now();
  if (now - adaptT > 700 && adaptN >= 4) {
    const avg = adaptSum / adaptN;
    if (avg > 30 && level > 0) { level--; fit(); }
    else if (avg < 14 && level < LEVELS.length - 1) { level++; fit(); }
    adaptT = now; adaptN = 0; adaptSum = 0;
  }
}

// --- barra de bloques con iconos 3D hechos con las texturas del wasm
const NAMES = ['Hierba', 'Tierra', 'Piedra', 'Tronco', 'Hojas', 'Arena', 'Tablas', 'Ladrillo', 'Cristal'];
let sel = 1;
const bar = document.getElementById('bar');
const texCanvas = (b, f) => {
  const c = document.createElement('canvas'); c.width = c.height = 16;
  const data = new Uint8ClampedArray(ex.memory.buffer, ex.tex() + (b * 3 + f) * 1024, 1024).slice();
  c.getContext('2d').putImageData(new ImageData(data, 16, 16), 0, 0);
  return c;
};
function icon(b) {
  const c = document.createElement('canvas'); c.width = c.height = 36;
  const g = c.getContext('2d'); g.imageSmoothingEnabled = false;
  const top = texCanvas(b, 0), side = texCanvas(b, 2);
  g.setTransform(1, 0.5, -1, 0.5, 18, 2); g.drawImage(top, 0, 0);
  g.setTransform(1, 0.5, 0, 1, 2, 10); g.drawImage(side, 0, 0); g.fillStyle = 'rgba(0,0,0,.22)'; g.fillRect(0, 0, 16, 16);
  g.setTransform(1, -0.5, 0, 1, 18, 18); g.drawImage(side, 0, 0); g.fillStyle = 'rgba(0,0,0,.4)'; g.fillRect(0, 0, 16, 16);
  return c;
}
NAMES.forEach((name, i) => {
  const d = document.createElement('div');
  d.title = name;
  d.appendChild(icon(i + 1));
  d.insertAdjacentHTML('beforeend', `<span>${i + 1}</span>`);
  d.addEventListener('pointerdown', (e) => { e.stopPropagation(); setSel(i + 1); });
  bar.appendChild(d);
});
const nameEl = document.getElementById('name');
let nameT;
function setSel(n) {
  sel = ((n - 1 + 9) % 9) + 1;
  [...bar.children].forEach((d, i) => d.classList.toggle('on', i + 1 === sel));
  nameEl.textContent = NAMES[sel - 1]; nameEl.style.opacity = 1;
  clearTimeout(nameT); nameT = setTimeout(() => { nameEl.style.opacity = 0; }, 1200);
}
setSel(1);

// --- entrada
const keys = new Set();
let ldx = 0, ldy = 0, act = 0, jumpBtn = false, joy = [0, 0];
addEventListener('keydown', (e) => {
  keys.add(e.code);
  if (e.code.startsWith('Digit')) { const n = +e.code.slice(5); if (n >= 1 && n <= 9) setSel(n); }
  if (e.code === 'KeyN') newWorld();
});
addEventListener('keyup', (e) => keys.delete(e.code));
addEventListener('blur', () => keys.clear());

if (!mobile) {
  help.addEventListener('click', () => cvs.requestPointerLock());
  cvs.addEventListener('click', () => { if (document.pointerLockElement !== cvs) cvs.requestPointerLock(); });
  document.addEventListener('pointerlockchange', () => { help.style.display = document.pointerLockElement === cvs ? 'none' : 'flex'; });
  addEventListener('mousemove', (e) => { if (document.pointerLockElement === cvs) { ldx += e.movementX; ldy += e.movementY; } });
  cvs.addEventListener('mousedown', (e) => { if (document.pointerLockElement === cvs) act = e.button === 2 ? 2 : e.button === 0 ? 1 : act; });
  cvs.addEventListener('contextmenu', (e) => e.preventDefault());
  addEventListener('wheel', (e) => setSel(sel + Math.sign(e.deltaY)));
} else {
  help.addEventListener('pointerdown', () => { help.style.display = 'none'; document.documentElement.requestFullscreen?.().catch(() => {}); });
  const stick = document.getElementById('stick'), knob = document.getElementById('knob');
  let stickId = null, lookId = null, lx = 0, ly = 0;
  const center = () => { const r = stick.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
  const moveStick = (t) => {
    const [cx, cy] = center();
    let dx = t.clientX - cx, dy = t.clientY - cy;
    const m = Math.hypot(dx, dy), R = 50;
    if (m > R) { dx *= R / m; dy *= R / m; }
    knob.style.transform = `translate(${dx}px,${dy}px)`;
    joy = [dx / R, -dy / R];
  };
  addEventListener('touchstart', (e) => {
    for (const t of e.changedTouches) {
      if (t.target.closest('.btn, #bar, #new')) continue;
      if (t.clientX < innerWidth * 0.4 && stickId === null) { stickId = t.identifier; moveStick(t); }
      else if (lookId === null) { lookId = t.identifier; lx = t.clientX; ly = t.clientY; }
    }
  }, { passive: false });
  addEventListener('touchmove', (e) => {
    e.preventDefault();
    for (const t of e.changedTouches) {
      if (t.identifier === stickId) moveStick(t);
      if (t.identifier === lookId) { ldx += (t.clientX - lx) * 1.3; ldy += (t.clientY - ly) * 1.3; lx = t.clientX; ly = t.clientY; }
    }
  }, { passive: false });
  const end = (e) => {
    for (const t of e.changedTouches) {
      if (t.identifier === stickId) { stickId = null; joy = [0, 0]; knob.style.transform = ''; }
      if (t.identifier === lookId) lookId = null;
    }
  };
  addEventListener('touchend', end); addEventListener('touchcancel', end);
  const hold = (id, fn) => {
    const el = document.getElementById(id); let iv;
    el.addEventListener('pointerdown', (e) => { e.stopPropagation(); fn(true); iv = setInterval(() => fn(true, true), 280); });
    const up = () => { clearInterval(iv); fn(false); };
    el.addEventListener('pointerup', up); el.addEventListener('pointercancel', up); el.addEventListener('pointerleave', up);
  };
  hold('bJump', (d) => { jumpBtn = d; });
  hold('bBreak', (d) => { if (d) act = 1; });
  hold('bPlace', (d, rep) => { if (d && !rep) act = 2; });
}

function newWorld() {
  seed = (Math.random() * 1e9) | 0;
  ex.init(seed, W, H);
  pendingEdits = [];
  workers.forEach((w) => w.postMessage({ type: 'seed', seed }));
}
document.getElementById('new').addEventListener('click', (e) => { e.stopPropagation(); newWorld(); });

function input() {
  const k = (...c) => c.some((x) => keys.has(x));
  let mx = (k('KeyD', 'ArrowRight') ? 1 : 0) - (k('KeyA', 'ArrowLeft') ? 1 : 0) + joy[0];
  let mz = (k('KeyW', 'ArrowUp') ? 1 : 0) - (k('KeyS', 'ArrowDown') ? 1 : 0) + joy[1];
  const m = Math.hypot(mx, mz); if (m > 1) { mx /= m; mz /= m; }
  return [mx, mz, (k('Space') || jumpBtn) ? 1 : 0];
}

// --- bucle
function logic(dt, inp, a) {
  ex.update(dt, inp[0], inp[1], inp[2], ldx, ldy, a, sel);
  ldx = ldy = 0;
  if (ex.edit()) pendingEdits.push([ex.edx(), ex.edy(), ex.edz(), ex.edb()]);
}
function renderLocal() {
  const t0 = performance.now();
  ex.render(0, 1);
  out.set(new Uint8ClampedArray(ex.memory.buffer, ex.fb(), W * H * 4));
  ctx.putImageData(img, 0, 0);
  frameDone(performance.now() - t0);
}
let last = performance.now(), fpsT = 0, fps = 0, shownLast = 0;
function tick(now) {
  const dt = (now - last) / 1000; last = now;
  logic(dt, input(), act); act = 0;
  if (workers.length) { if (busy === 0) dispatch(); } else renderLocal();
  fpsT += dt;
  if (fpsT > 0.5) { fps = Math.round((shown - shownLast) / fpsT); shownLast = shown; fpsT = 0; }
  hud.textContent = `${fps} fps · ${W}×${H} · ${workers.length || 1} hilo${workers.length > 1 ? 's' : ''} · ${renderMs.toFixed(0)} ms`;
  requestAnimationFrame(tick);
}

// API para pruebas automáticas (?capture desactiva el bucle y los hilos)
window.lab = {
  ex,
  step(n = 1, inp = {}) {
    for (let i = 0; i < n; i++) { logic(1 / 30, [inp.mx || 0, inp.mz || 0, inp.jump ? 1 : 0], i === 0 ? (inp.act || 0) : 0); }
    renderLocal();
    return this.state();
  },
  look(dx, dy) { ldx += dx; ldy += dy; },
  sel: setSel,
  state: () => ({ p: [ex.px(), ex.py(), ex.pz()], ground: ex.ground(), tgt: ex.tgt(),
    t: [ex.tx(), ex.ty(), ex.tz()], W, H, threads: workers.length, fps, renderMs, shown }),
  ready: true,
};
if (capture) help.style.display = 'none';
else requestAnimationFrame(tick);
