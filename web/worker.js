// Hilo de render: tiene su propia copia del wasm y del mundo, recibe la cámara
// y los cambios de bloques, y dibuja las filas y0, y0+step, ...
let ex = null;
onmessage = async ({ data: m }) => {
  if (m.type === 'init') {
    const inst = await WebAssembly.instantiate(m.mod, {});
    ex = inst.exports;
    ex.init(m.seed, m.W, m.H);
    postMessage({ type: 'ready' });
    return;
  }
  if (!ex) return;
  if (m.type === 'seed') { ex.init(m.seed, ex.width(), ex.height()); return; }
  if (m.type === 'frame') {
    for (const e of m.edits) ex.set(e[0], e[1], e[2], e[3]);
    ex.resize(m.W, m.H);
    ex.setcam(...m.cam);
    ex.render(m.y0, m.step);
    const rows = Math.ceil((m.H - m.y0) / m.step), rw = m.W * 4;
    const out = new Uint8ClampedArray(rows * rw);
    const fb = new Uint8ClampedArray(ex.memory.buffer, ex.fb(), m.W * m.H * 4);
    for (let i = 0; i < rows; i++) { const y = m.y0 + i * m.step; out.set(fb.subarray(y * rw, y * rw + rw), i * rw); }
    postMessage({ type: 'rows', id: m.id, W: m.W, H: m.H, y0: m.y0, step: m.step, data: out }, [out.buffer]);
  }
};
