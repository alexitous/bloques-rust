//! Bloques en Rust: clon de Minecraft que compila a WebAssembly.
//!
//! Aquí está todo el juego: generación del mundo (isla con océano), física,
//! romper/poner bloques, texturas generadas al arrancar y un trazador de rayos
//! de vóxeles con sombras del sol, oclusión ambiental suave, agua con reflejos
//! y refracción, hojas y cristal transparentes, nubes y niebla.
//!
//! El JS (web/main.js) solo pasa la entrada, reparte filas de la imagen entre
//! varios Web Workers (cada uno con su propia instancia de este módulo) y copia
//! el framebuffer al canvas. La interfaz es un puñado de funciones `extern "C"`.

use std::ptr::addr_of_mut;

// ------------------------------------------------------------------ constantes
const SX: i32 = 256; // ancho del mundo (x)
const SZ: i32 = 256; // fondo del mundo (z)
const SY: i32 = 64; // alto del mundo (y)
const SEA: i32 = 20; // nivel del mar
const MAXD: f32 = 76.0; // distancia de visión
const TANF: f32 = 0.72; // tan(fov / 2)
const SUN: V3 = [0.458, 0.814, 0.356]; // dirección del sol (normalizada)
const MAXW: i32 = 640;
const MAXH: i32 = 360;
const DT: f32 = 1.0 / 120.0; // paso fijo de la física

// bloques
const AIR: u8 = 0;
const GRASS: u8 = 1;
const DIRT: u8 = 2;
const STONE: u8 = 3;
const LOG: u8 = 4;
const LEAVES: u8 = 5;
const SAND: u8 = 6;
const PLANKS: u8 = 7;
const BRICK: u8 = 8;
const GLASS: u8 = 9;
const WATER: u8 = 10;
const NBLOCKS: usize = 11;

// caras de textura
const TOP: usize = 0;
const BOTTOM: usize = 1;
const SIDE: usize = 2;

type V3 = [f32; 3];

// ------------------------------------------------------------------ utilidades
fn hash(x: i32, z: i32, s: i32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((z as u32).wrapping_mul(668_265_263))
        .wrapping_add((s as u32).wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// aleatorio en [0, 1)
fn rnd(x: i32, z: i32, s: i32) -> f32 {
    (hash(x, z, s) & 0xffff) as f32 / 65536.0
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn frac(v: f32) -> f32 {
    v - v.floor()
}

fn ifloor(v: f32) -> i32 {
    v.floor() as i32
}

/// ruido de valor 2D con interpolación suave
fn noise(x: f32, z: f32, cell: f32, s: i32) -> f32 {
    let (gx, gz) = (x / cell, z / cell);
    let (ix, iz) = (ifloor(gx), ifloor(gz));
    let (tx, tz) = (smooth(frac(gx)), smooth(frac(gz)));
    lerp(
        lerp(rnd(ix, iz, s), rnd(ix + 1, iz, s), tx),
        lerp(rnd(ix, iz + 1, s), rnd(ix + 1, iz + 1, s), tx),
        tz,
    )
}

// ------------------------------------------------------------------ color (RGBA en un u32, R en el byte bajo)
fn rgb(r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| v.clamp(0.0, 255.0) as u32;
    c(r) | (c(g) << 8) | (c(b) << 16) | 0xff00_0000
}

fn ch(c: u32, s: u32) -> f32 {
    ((c >> s) & 255) as f32
}

fn mixc(a: u32, b: u32, k: f32) -> u32 {
    rgb(lerp(ch(a, 0), ch(b, 0), k), lerp(ch(a, 8), ch(b, 8), k), lerp(ch(a, 16), ch(b, 16), k))
}

fn mulc(c: u32, r: f32, g: f32, b: f32) -> u32 {
    rgb(ch(c, 0) * r, ch(c, 8) * g, ch(c, 16) * b)
}

fn scale(k: f32, r: f32, g: f32, b: f32) -> u32 {
    rgb(r * k, g * k, b * k)
}

// ------------------------------------------------------------------ texturas (16x16)
fn tn(u: i32, v: i32, s: i32) -> f32 {
    rnd(u, v, s)
}

/// ruido suave que se repite cada 16 texels
fn tsm(u: i32, v: i32, s: i32) -> f32 {
    let (iu, iv) = (u >> 2, v >> 2);
    let fu = smooth((u & 3) as f32 * 0.25);
    let fv = smooth((v & 3) as f32 * 0.25);
    let r = |a: i32, b: i32| rnd(a & 3, b & 3, s);
    lerp(lerp(r(iu, iv), r(iu + 1, iv), fu), lerp(r(iu, iv + 1), r(iu + 1, iv + 1), fu), fv)
}

fn tgrass(u: i32, v: i32) -> u32 {
    let k = 0.8 + 0.22 * tn(u, v, 101) + 0.22 * (tsm(u, v, 102) - 0.5);
    scale(k, 92.0, 150.0, 52.0)
}

fn tdirt(u: i32, v: i32) -> u32 {
    let n = tn(u, v, 201);
    let k = if n > 0.93 { 0.6 } else if n < 0.05 { 1.18 } else { 0.8 + 0.28 * n };
    scale(k, 134.0, 96.0, 66.0)
}

/// color del texel (u, v) de la cara f del bloque b (alfa 0 = transparente)
fn gentex(b: u8, f: usize, u: i32, v: i32) -> u32 {
    let n = tn(u, v, b as i32 * 7 + f as i32);
    let m = tsm(u, v, b as i32 * 3 + 11);
    match b {
        GRASS => {
            if f == BOTTOM {
                tdirt(u, v)
            } else if f == TOP {
                tgrass(u, v)
            } else {
                // franja de césped irregular en el lateral
                let d = 2 + (hash(u, 0, 91) & 3) as i32;
                if v < d { tgrass(u, v) } else { tdirt(u, v) }
            }
        }
        DIRT => tdirt(u, v),
        STONE => {
            let mut k = 0.7 + 0.25 * m + 0.13 * n;
            if (m - 0.5).abs() < 0.05 {
                k *= 0.8; // vetas
            }
            scale(k, 128.0, 128.0, 130.0)
        }
        LOG => {
            if f != SIDE {
                // anillos
                let d = (2 * u - 15).abs().max((2 * v - 15).abs()) >> 1;
                if d != 7 {
                    let k = if d & 1 == 1 { 0.84 } else { 1.0 } * (0.92 + 0.12 * n);
                    return scale(k, 184.0, 148.0, 92.0);
                }
            }
            // corteza con vetas verticales
            let mut k = 0.66 + 0.24 * tn(u, 0, 44) + 0.14 * n;
            if tn(u, v >> 2, 45) > 0.8 {
                k *= 0.72;
            }
            scale(k, 106.0, 82.0, 50.0)
        }
        LEAVES => {
            if n < 0.24 {
                return 0; // hueco
            }
            scale(0.58 + 0.5 * tn(u, v, 55), 66.0, 156.0, 44.0)
        }
        SAND => {
            let k = if n > 0.94 { 0.8 } else { 0.9 + 0.12 * n };
            scale(k, 220.0, 205.0, 156.0)
        }
        PLANKS => {
            let r = v >> 2;
            let mut k = 0.84 + 0.11 * tn(v, (u + r * 5) >> 3, 77) + 0.05 * n;
            if u == (r * 7 + 5) & 15 {
                k = 0.64; // junta vertical
            }
            if v & 3 == 3 {
                k = 0.56; // junta horizontal
            }
            scale(k, 186.0, 150.0, 94.0)
        }
        BRICK => {
            let r = v >> 2;
            let o = u + ((r & 1) << 2);
            if v & 3 == 3 || o & 7 == 7 {
                scale(0.88 + 0.12 * n, 196.0, 190.0, 178.0) // mortero
            } else {
                scale(0.8 + 0.24 * tn(o >> 3, r, 88) + 0.08 * n, 156.0, 66.0, 50.0)
            }
        }
        GLASS => {
            if u == 0 || u == 15 || v == 0 || v == 15 {
                rgb(214.0, 232.0, 238.0)
            } else if (u - v == 4 || u - v == 5) && u > 5 && u < 12 {
                rgb(240.0, 250.0, 255.0)
            } else {
                0
            }
        }
        _ => scale(0.85 + 0.2 * m + 0.05 * n, 45.0, 95.0, 175.0), // agua
    }
}

// ------------------------------------------------------------------ estado
/// resultado de lanzar un rayo
#[derive(Clone, Copy)]
struct Hit {
    b: u8,
    cell: [i32; 3],
    side: usize, // eje de la cara tocada
    step: i32,   // sentido del paso en ese eje
    t: f32,
    p: V3, // punto tocado
    u: f32,
    v: f32,
    face: usize,
    tu: i32,
    tv: i32,
}

impl Hit {
    fn normal(&self) -> V3 {
        let mut n = [0.0; 3];
        n[self.side] = -self.step as f32;
        n
    }
    /// celda vacía delante de la cara (donde se pondría un bloque)
    fn front(&self) -> [i32; 3] {
        let mut c = self.cell;
        c[self.side] -= self.step;
        c
    }
}

struct Game {
    world: Vec<u8>,
    fb: Vec<u32>,
    tex: Vec<u32>,
    w: i32,
    h: i32,
    seed: i32,
    time: f32,
    maxh: i32,
    // jugador (pies)
    p: V3,
    vy: f32,
    yaw: f32,
    pitch: f32,
    ground: bool,
    inwater: bool,
    acc: f32,
    // cámara
    eye: V3,
    fwd: V3,
    right: V3,
    up: V3,
    uw: bool, // ojo bajo el agua
    // bloque apuntado y celda donde se pondría uno nuevo
    target: Option<([i32; 3], [i32; 3])>,
    // última modificación (para avisar a los hilos de render)
    edit: Option<[i32; 4]>,
}

static mut GAME: Option<Game> = None;

#[allow(static_mut_refs)]
fn game() -> &'static mut Game {
    // SAFETY: wasm sin hilos compartidos; cada instancia tiene su propia memoria
    unsafe { (*addr_of_mut!(GAME)).get_or_insert_with(Game::new) }
}

impl Game {
    fn new() -> Self {
        let mut g = Game {
            world: vec![0; (SX * SZ * SY) as usize],
            fb: vec![0; (MAXW * MAXH) as usize],
            tex: vec![0; NBLOCKS * 3 * 256],
            w: 320,
            h: 180,
            seed: 1,
            time: 0.0,
            maxh: SY - 1,
            p: [0.0; 3],
            vy: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            ground: false,
            inwater: false,
            acc: 0.0,
            eye: [0.0; 3],
            fwd: [0.0, 0.0, 1.0],
            right: [-1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            uw: false,
            target: None,
            edit: None,
        };
        for b in 1..NBLOCKS {
            for f in 0..3 {
                for i in 0..256i32 {
                    g.tex[(b * 3 + f) * 256 + i as usize] = gentex(b as u8, f, i & 15, i >> 4);
                }
            }
        }
        g
    }

    // -------------------------------------------------------------- mundo
    fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 {
            return STONE;
        }
        if y >= SY {
            return AIR;
        }
        if (x as u32) >= SX as u32 || (z as u32) >= SZ as u32 {
            // fuera de la isla: océano infinito con fondo de arena
            return if y > SEA { AIR } else if y < SEA - 6 { SAND } else { WATER };
        }
        // SAFETY: x, y, z comprobados arriba; world mide SX * SZ * SY
        unsafe { *self.world.get_unchecked((x + (z << 8) + (y << 16)) as usize) }
    }

    fn set(&mut self, x: i32, y: i32, z: i32, b: u8) {
        if !(0..SY).contains(&y) || !(0..SX).contains(&x) || !(0..SZ).contains(&z) {
            return;
        }
        if b != AIR && y > self.maxh {
            self.maxh = y;
        }
        self.world[(x + (z << 8) + (y << 16)) as usize] = b;
    }

    /// sólido para la física: el agua no; los bordes de la isla son pared
    fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        if !(0..SX).contains(&x) || !(0..SZ).contains(&z) {
            return true;
        }
        let b = self.get(x, y, z);
        b != AIR && b != WATER
    }

    /// tapa la luz ambiental (oclusión): todo menos aire, agua y cristal
    fn occludes(&self, x: i32, y: i32, z: i32) -> bool {
        !matches!(self.get(x, y, z), AIR | WATER | GLASS)
    }

    fn texel(&self, b: u8, face: usize, tu: i32, tv: i32) -> u32 {
        // SAFETY: b < NBLOCKS, face < 3 y tu, tv en 0..16 por construcción
        unsafe { *self.tex.get_unchecked((b as usize * 3 + face) * 256 + ((tv & 15) * 16 + (tu & 15)) as usize) }
    }

    fn top(&self, x: i32, z: i32) -> i32 {
        (0..SY).rev().find(|&y| self.solid(x, y, z)).unwrap_or(-1)
    }

    // -------------------------------------------------------------- generación
    fn generate(&mut self) {
        self.world.fill(0);
        self.maxh = SEA;
        let s = self.seed;
        for x in 0..SX {
            for z in 0..SZ {
                let (fx, fz) = (x as f32, z as f32);
                // colinas grandes + detalle + montañas
                let mut hf = 15.0 + noise(fx, fz, 42.0, s) * 22.0 + noise(fx, fz, 12.0, s + 1) * 6.0;
                hf += 26.0 * (noise(fx, fz, 30.0, s + 2) - 0.62).max(0.0);
                // la isla baja hacia el mar cerca de los bordes
                let e = x.min(SX - 1 - x).min(z).min(SZ - 1 - z);
                if e < 26 {
                    hf -= (26 - e) as f32 * 0.75;
                }
                let h = hf.max(4.0) as i32;
                for y in 0..=h.max(SEA) {
                    let mut b = if y > h {
                        WATER
                    } else if y < h - 3 {
                        STONE
                    } else if h <= SEA + 1 {
                        SAND
                    } else if y == h {
                        GRASS
                    } else {
                        DIRT
                    };
                    if h > 40 && b == GRASS {
                        b = STONE; // cimas desnudas
                    }
                    self.set(x, y, z, b);
                }
            }
        }
        for x in 3..SX - 3 {
            for z in 3..SZ - 3 {
                if rnd(x, z, s + 9) < 0.014 {
                    self.tree(x, z);
                }
            }
        }
    }

    fn tree(&mut self, x: i32, z: i32) {
        let h = self.top(x, z);
        if self.get(x, h, z) != GRASS {
            return;
        }
        let th = 4 + (hash(x, z, self.seed + 3) % 3) as i32;
        for dy in th - 2..=th + 1 {
            let r = if dy >= th { 1 } else { 2 };
            for dx in -r..=r {
                for dz in -r..=r {
                    let corner = dx * dx == r * r && dz * dz == r * r;
                    if corner && (dy >= th || hash(x + dx, z + dz, dy + self.seed) & 1 == 1) {
                        continue;
                    }
                    if self.get(x + dx, h + dy, z + dz) == AIR {
                        self.set(x + dx, h + dy, z + dz, LEAVES);
                    }
                }
            }
        }
        for i in 1..=th {
            self.set(x, h + i, z, LOG);
        }
    }

    // -------------------------------------------------------------- física
    fn collide(&self, x: f32, y: f32, z: f32) -> bool {
        for i in ifloor(x - 0.3)..=ifloor(x + 0.3) {
            for j in ifloor(y)..=ifloor(y + 1.79) {
                for k in ifloor(z - 0.3)..=ifloor(z + 0.3) {
                    if self.solid(i, j, k) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn step(&mut self, mx: f32, mz: f32, jump: bool) {
        let [px, py, pz] = self.p;
        self.inwater = self.get(ifloor(px), ifloor(py + 0.5), ifloor(pz)) == WATER;
        let spd = if self.inwater { 2.6 } else { 4.4 };
        let (sy, cy) = self.yaw.sin_cos();
        let vx = (sy * mz - cy * mx) * spd;
        let vz = (cy * mz + sy * mx) * spd;
        let mut blocked = false;
        let nx = self.p[0] + vx * DT;
        if self.collide(nx, self.p[1], self.p[2]) { blocked = true } else { self.p[0] = nx }
        let nz = self.p[2] + vz * DT;
        if self.collide(self.p[0], self.p[1], nz) { blocked = true } else { self.p[2] = nz }
        if self.inwater {
            // nadar: poca gravedad, rozamiento y saltar = subir
            self.vy = self.vy * 0.96 - 9.0 * DT;
            if jump || blocked {
                self.vy = (self.vy + 30.0 * DT).min(4.0);
            }
            self.vy = self.vy.max(-4.0);
        } else {
            if self.ground && (jump || blocked) {
                self.vy = 8.2; // salto (y auto-salto en escalones)
                self.ground = false;
            }
            self.vy = (self.vy - 26.0 * DT).max(-45.0);
        }
        let ny = self.p[1] + self.vy * DT;
        if self.collide(self.p[0], ny, self.p[2]) {
            if self.vy < 0.0 {
                self.ground = true;
                let snap = ny.floor() + 1.0;
                if !self.collide(self.p[0], snap, self.p[2]) {
                    self.p[1] = snap;
                }
            }
            self.vy = 0.0;
        } else {
            self.p[1] = ny;
            self.ground = false;
        }
    }

    // -------------------------------------------------------------- rayos
    /// DDA por la rejilla (Amanatides & Woo).
    /// mode 0: normal; 1: el agua es aire; 2: rayo de sombra (agua y cristal son aire)
    fn trace(&self, o: V3, d: V3, maxd: f32, mode: u8) -> Option<Hit> {
        // variables sueltas (no arrays indexados por eje) para que vivan en
        // registros: es el bucle más caliente de todo el juego
        let (mut x, mut y, mut z) = (ifloor(o[0]), ifloor(o[1]), ifloor(o[2]));
        let mut prev = self.get(x, y, z);
        let axis = |dv: f32, ov: f32, c: i32| -> (i32, f32, f32) {
            if dv > 0.0 {
                let td = 1.0 / dv;
                (1, td, ((c + 1) as f32 - ov) * td)
            } else if dv < 0.0 {
                let td = -1.0 / dv;
                (-1, td, (ov - c as f32) * td)
            } else {
                (0, 1e30, 1e30)
            }
        };
        let (sx, tdx, mut tmx) = axis(d[0], o[0], x);
        let (sy, tdy, mut tmy) = axis(d[1], o[1], y);
        let (sz, tdz, mut tmz) = axis(d[2], o[2], z);
        loop {
            let (side, t);
            if tmx < tmy && tmx < tmz {
                x += sx;
                t = tmx;
                tmx += tdx;
                side = 0;
            } else if tmy < tmz {
                y += sy;
                t = tmy;
                tmy += tdy;
                side = 1;
            } else {
                z += sz;
                t = tmz;
                tmz += tdz;
                side = 2;
            }
            if t > maxd {
                return None;
            }
            // por encima de todo lo construido y subiendo: no hay nada más
            if y > self.maxh && sy >= 0 {
                return None;
            }
            let b = self.get(x, y, z);
            if b != AIR
                && !(b == WATER && (mode != 0 || prev == WATER))
                && !(b == GLASS && (mode == 2 || prev == GLASS))
            {
                let step = [sx, sy, sz][side];
                let h = self.face_hit(b, [x, y, z], side, step, t, o, d);
                // transparencia por texel en hojas y cristal
                if !((b == GLASS || b == LEAVES) && self.texel(b, h.face, h.tu, h.tv) >> 24 == 0) {
                    return Some(h);
                }
            }
            prev = b;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn face_hit(&self, b: u8, cell: [i32; 3], side: usize, step: i32, t: f32, o: V3, d: V3) -> Hit {
        let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
        let (u, v, face) = match side {
            0 => (p[2], p[1], SIDE),
            1 => (p[0], p[2], if d[1] < 0.0 { TOP } else { BOTTOM }),
            _ => (p[0], p[1], SIDE),
        };
        let (u, v) = (frac(u), frac(v));
        let tu = (u * 16.0) as i32 & 15;
        let mut tv = (v * 16.0) as i32 & 15;
        if face == SIDE {
            tv = 15 - tv;
        }
        Hit { b, cell, side, step, t, p, u, v, face, tu, tv }
    }

    // -------------------------------------------------------------- iluminación
    /// oclusión ambiental suave: 0 (rincón) .. 3 (abierto), interpolada en la cara
    fn ao(&self, h: &Hit) -> f32 {
        let c = h.front();
        let nb = |du: i32, dv: i32| -> i32 {
            let o = match h.side {
                0 => self.occludes(c[0], c[1] + dv, c[2] + du),
                1 => self.occludes(c[0] + du, c[1], c[2] + dv),
                _ => self.occludes(c[0] + du, c[1] + dv, c[2]),
            };
            o as i32
        };
        let corner = |s1: i32, s2: i32, cc: i32| if s1 == 1 && s2 == 1 { 0.0 } else { (3 - s1 - s2 - cc) as f32 };
        let (l, r, dn, up) = (nb(-1, 0), nb(1, 0), nb(0, -1), nb(0, 1));
        lerp(
            lerp(corner(l, dn, nb(-1, -1)), corner(r, dn, nb(1, -1)), h.u),
            lerp(corner(l, up, nb(-1, 1)), corner(r, up, nb(1, 1)), h.u),
            h.v,
        )
    }

    /// color iluminado de un punto. full: con sombras y oclusión (barato si no)
    fn shade(&self, h: &Hit, full: bool) -> u32 {
        let c = self.texel(h.b, h.face, h.tu, h.tv);
        let n = h.normal();
        let ndl = (n[0] * SUN[0] + n[1] * SUN[1] + n[2] * SUN[2]).max(0.0);
        let amb = 0.46 + 0.12 * n[1]; // el cielo ilumina más desde arriba
        let mut sun = ndl;
        let mut aof = 1.0;
        if full {
            aof = 0.5 + self.ao(h) / 6.0;
            if ndl > 0.0 {
                let o = [h.p[0] + n[0] * 0.002, h.p[1] + n[1] * 0.002, h.p[2] + n[2] * 0.002];
                if self.trace(o, SUN, 40.0, 2).is_some() {
                    sun = 0.0;
                }
            }
        }
        mulc(
            c,
            aof * (amb * 0.95 + sun * 0.98),
            aof * (amb * 1.02 + sun * 0.92),
            aof * (amb * 1.2 + sun * 0.8),
        )
    }

    // -------------------------------------------------------------- cielo
    /// degradado del cielo (también color de la niebla)
    fn fogc(dy: f32) -> u32 {
        let k = dy.clamp(0.0, 1.0).sqrt();
        rgb(lerp(188.0, 72.0, k), lerp(216.0, 128.0, k), lerp(248.0, 222.0, k))
    }

    fn fogk(t: f32) -> f32 {
        smooth(((t - 38.0) / 38.0).clamp(0.0, 1.0))
    }

    fn sky(&self, d: V3) -> u32 {
        let mut c = Self::fogc(d[1]);
        // sol y halo
        let s = (d[0] * SUN[0] + d[1] * SUN[1] + d[2] * SUN[2]).max(0.0);
        if s > 0.9985 {
            return rgb(255.0, 252.0, 235.0);
        }
        c = mixc(c, 0xffb4_e6ff, (s.powi(128) * 0.9).min(0.6));
        // nubes cúbicas en un plano a y = 100 que se desplazan con el tiempo
        if d[1] > 0.03 {
            let t = (100.0 - self.eye[1]) / d[1];
            let x = self.eye[0] + d[0] * t + self.time * 2.0;
            let z = self.eye[2] + d[2] * t;
            let n = noise(ifloor(x / 12.0) as f32, ifloor(z / 12.0) as f32, 3.2, self.seed + 50);
            if n > 0.6 {
                c = mixc(c, 0xfffc_f8f6, 0.88 * (1.6 - t / 450.0).clamp(0.0, 1.0));
            }
        }
        c
    }

    // -------------------------------------------------------------- render
    /// color de un rayo desde el ojo
    fn pixel(&self, d: V3) -> u32 {
        let hit = self.trace(self.eye, d, MAXD, self.uw as u8);
        if self.uw {
            // bajo el agua: todo teñido de azul
            let (c, t) = match hit {
                Some(h) => (self.shade(&h, true), h.t),
                None => (self.sky(d), 20.0),
            };
            return mixc(mulc(c, 0.55, 0.8, 1.0), 0xff70_421a, (0.25 + t / 16.0).clamp(0.0, 1.0));
        }
        let Some(h) = hit else { return self.sky(d) };
        let fog = Self::fogc(d[1]);
        if h.b == WATER {
            return mixc(self.water(&h, d), fog, Self::fogk(h.t));
        }
        let mut c = self.shade(&h, true);
        // contorno del bloque apuntado
        if let Some((t, _)) = self.target
            && t == h.cell
            && (h.u < 0.025 || h.u > 0.975 || h.v < 0.025 || h.v > 0.975)
        {
            c = mulc(c, 0.15, 0.15, 0.15);
        }
        mixc(c, fog, Self::fogk(h.t))
    }

    /// agua: normal con olas, reflejo + lo de debajo, mezclados por fresnel
    fn water(&self, h: &Hit, d: V3) -> u32 {
        const DEEP: u32 = 0xff6e_3c14;
        let [px, py, pz] = h.p;
        let tm = self.time;
        let nx = 0.035 * (px * 1.9 + tm * 1.6).sin() + 0.025 * (pz * 2.7 + px + tm * 2.1).sin();
        let nz = 0.035 * (pz * 2.2 - tm * 1.3).sin() + 0.025 * (px * 3.1 + pz - tm * 1.7).sin();
        let dot = d[0] * nx + d[1] + d[2] * nz;
        let r = [d[0] - 2.0 * dot * nx, (d[1] - 2.0 * dot).abs(), d[2] - 2.0 * dot * nz];
        let k = 1.0 - dot.abs().min(1.0);
        let fresnel = 0.04 + 0.96 * k.powi(5);
        // reflejo
        let refl = match self.trace([px, py + 0.002, pz], r, 40.0, 1) {
            Some(rh) => mixc(self.shade(&rh, false), Self::fogc(r[1]), Self::fogk(rh.t)),
            None => self.sky(r),
        };
        // lo que hay bajo la superficie, más azul cuanto más hondo
        let below = self.trace([px, py - 0.002, pz], [d[0] + nx * 0.5, d[1], d[2] + nz * 0.5], 24.0, 1);
        let (c, depth) = match below {
            Some(bh) => (mulc(self.shade(&bh, false), 0.62, 0.86, 1.0), 1.0 - 1.0 / (1.0 + bh.t * 0.45)),
            None => (DEEP, 1.0),
        };
        let c = mixc(c, DEEP, depth * 0.92);
        mixc(c, refl, 0.12 + fresnel * 0.88)
    }

    fn render(&mut self, y0: i32, ystep: i32) {
        let (w, h) = (self.w, self.h);
        let aspect = w as f32 / h as f32;
        let mut y = y0;
        while y < h {
            let sy = TANF * (1.0 - (2 * y + 1) as f32 / h as f32);
            for x in 0..w {
                let sx = TANF * aspect * ((2 * x + 1) as f32 / w as f32 - 1.0);
                let mut d = [
                    self.fwd[0] + self.right[0] * sx + self.up[0] * sy,
                    self.fwd[1] + self.up[1] * sy,
                    self.fwd[2] + self.right[2] * sx + self.up[2] * sy,
                ];
                let inv = 1.0 / (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                d.iter_mut().for_each(|v| *v *= inv);
                self.fb[(y * w + x) as usize] = self.pixel(d);
            }
            y += ystep;
        }
        // punto de mira (solo en las filas de este hilo)
        let (cx, cy) = (w / 2, h / 2);
        let mine = |yy: i32| (yy - y0).rem_euclid(ystep) == 0;
        for i in -5..=5 {
            if mine(cy) {
                self.fb[(cy * w + cx + i) as usize] ^= 0x00ff_ffff;
            }
            if i != 0 && mine(cy + i) {
                self.fb[((cy + i) * w + cx) as usize] ^= 0x00ff_ffff;
            }
        }
    }

    // -------------------------------------------------------------- juego
    fn camera(&mut self) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.fwd = [sy * cp, sp, cy * cp];
        self.right = [-cy, 0.0, sy];
        self.up = [-sp * sy, cp, -sp * cy];
        self.eye = [self.p[0], self.p[1] + 1.62, self.p[2]];
        self.uw = self.get(ifloor(self.eye[0]), ifloor(self.eye[1]), ifloor(self.eye[2])) == WATER;
    }

    fn pick(&mut self) {
        self.target = self.trace(self.eye, self.fwd, 5.0, 1).map(|h| (h.cell, h.front()));
    }

    fn init(&mut self, seed: i32, w: i32, h: i32) {
        self.seed = seed;
        self.resize(w, h);
        self.generate();
        // aparecer en hierba cerca del centro
        let (mut x, mut z) = (SX / 2, SZ / 2);
        for i in 0..400 {
            let t = self.top(x, z);
            if t > SEA && self.get(x, t, z) == GRASS {
                break;
            }
            x = SX / 2 - 40 + (hash(i, 1, seed) % 80) as i32;
            z = SZ / 2 - 40 + (hash(i, 2, seed) % 80) as i32;
        }
        self.p = [x as f32 + 0.5, (self.top(x, z) + 1) as f32, z as f32 + 0.5];
        self.vy = 0.0;
        self.acc = 0.0;
        self.yaw = 0.6;
        self.pitch = -0.12;
        self.camera();
    }

    fn resize(&mut self, w: i32, h: i32) {
        self.w = w.clamp(16, MAXW);
        self.h = h.clamp(16, MAXH);
    }

    #[allow(clippy::too_many_arguments)]
    fn update(&mut self, dt: f32, mx: f32, mz: f32, jump: bool, ldx: f32, ldy: f32, act: i32, sel: i32) {
        self.edit = None;
        self.yaw -= ldx * 0.0035;
        self.pitch = (self.pitch - ldy * 0.0035).clamp(-1.55, 1.55);
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;
        self.acc += dt;
        let mut n = 0;
        while self.acc >= DT && n < 16 {
            self.step(mx, mz, jump);
            self.acc -= DT;
            n += 1;
        }
        self.camera();
        self.pick();
        let Some((t, q)) = self.target else { return };
        if act == 1 {
            self.set(t[0], t[1], t[2], AIR);
            self.edit = Some([t[0], t[1], t[2], AIR as i32]);
            self.pick();
        } else if act == 2 && (1..=9).contains(&sel) {
            let old = self.get(q[0], q[1], q[2]);
            if old == AIR || old == WATER {
                self.set(q[0], q[1], q[2], sel as u8);
                if self.collide(self.p[0], self.p[1], self.p[2]) {
                    self.set(q[0], q[1], q[2], old); // no dentro del jugador
                } else {
                    self.edit = Some([q[0], q[1], q[2], sel]);
                }
            }
            self.pick();
        }
    }
}

// ------------------------------------------------------------------ interfaz con JS
#[unsafe(no_mangle)]
pub extern "C" fn init(seed: i32, w: i32, h: i32) {
    game().init(seed, w, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn resize(w: i32, h: i32) {
    game().resize(w, h)
}

/// lógica de un fotograma (sin dibujar). act: 1 romper, 2 poner el bloque sel (1..9)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn update(dt: f32, mx: f32, mz: f32, jump: i32, ldx: f32, ldy: f32, act: i32, sel: i32) {
    game().update(dt, mx, mz, jump != 0, ldx, ldy, act, sel)
}

/// dibuja las filas y0, y0 + ystep, ...
#[unsafe(no_mangle)]
pub extern "C" fn render(y0: i32, ystep: i32) {
    game().render(y0, ystep.max(1))
}

/// los hilos de render reciben aquí el estado del hilo principal
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn setcam(x: f32, y: f32, z: f32, yaw: f32, pitch: f32, time: f32, tgt: i32, tx: i32, ty: i32, tz: i32) {
    let g = game();
    g.p = [x, y, z];
    g.yaw = yaw;
    g.pitch = pitch;
    g.time = time;
    g.camera();
    g.target = (tgt != 0).then_some(([tx, ty, tz], [tx, ty, tz]));
}

#[unsafe(no_mangle)]
pub extern "C" fn teleport(x: f32, y: f32, z: f32, yaw: f32, pitch: f32) {
    let g = game();
    g.p = [x, y, z];
    g.yaw = yaw;
    g.pitch = pitch;
    g.vy = 0.0;
    g.camera();
    g.pick();
}

#[unsafe(no_mangle)]
pub extern "C" fn get(x: i32, y: i32, z: i32) -> i32 {
    game().get(x, y, z) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn set(x: i32, y: i32, z: i32, b: i32) {
    game().set(x, y, z, b as u8)
}

#[unsafe(no_mangle)]
pub extern "C" fn collide(x: f32, y: f32, z: f32) -> i32 {
    game().collide(x, y, z) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn fb() -> *const u32 {
    game().fb.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn tex() -> *const u32 {
    game().tex.as_ptr()
}

// lectura del estado
#[unsafe(no_mangle)] pub extern "C" fn px() -> f32 { game().p[0] }
#[unsafe(no_mangle)] pub extern "C" fn py() -> f32 { game().p[1] }
#[unsafe(no_mangle)] pub extern "C" fn pz() -> f32 { game().p[2] }
#[unsafe(no_mangle)] pub extern "C" fn yaw() -> f32 { game().yaw }
#[unsafe(no_mangle)] pub extern "C" fn pitch() -> f32 { game().pitch }
#[unsafe(no_mangle)] pub extern "C" fn time() -> f32 { game().time }
#[unsafe(no_mangle)] pub extern "C" fn ground() -> i32 { game().ground as i32 }
#[unsafe(no_mangle)] pub extern "C" fn inwater() -> i32 { game().inwater as i32 }
#[unsafe(no_mangle)] pub extern "C" fn tgt() -> i32 { game().target.is_some() as i32 }
#[unsafe(no_mangle)] pub extern "C" fn tx() -> i32 { game().target.map_or(0, |t| t.0[0]) }
#[unsafe(no_mangle)] pub extern "C" fn ty() -> i32 { game().target.map_or(0, |t| t.0[1]) }
#[unsafe(no_mangle)] pub extern "C" fn tz() -> i32 { game().target.map_or(0, |t| t.0[2]) }
#[unsafe(no_mangle)] pub extern "C" fn edit() -> i32 { game().edit.is_some() as i32 }
#[unsafe(no_mangle)] pub extern "C" fn edx() -> i32 { game().edit.map_or(0, |e| e[0]) }
#[unsafe(no_mangle)] pub extern "C" fn edy() -> i32 { game().edit.map_or(0, |e| e[1]) }
#[unsafe(no_mangle)] pub extern "C" fn edz() -> i32 { game().edit.map_or(0, |e| e[2]) }
#[unsafe(no_mangle)] pub extern "C" fn edb() -> i32 { game().edit.map_or(0, |e| e[3]) }
#[unsafe(no_mangle)] pub extern "C" fn width() -> i32 { game().w }
#[unsafe(no_mangle)] pub extern "C" fn height() -> i32 { game().h }
#[unsafe(no_mangle)] pub extern "C" fn world_size() -> i32 { SX }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mundo_y_fisica() {
        let g = game();
        g.init(777, 160, 90);
        for _ in 0..60 {
            g.update(1.0 / 30.0, 0.0, 0.0, false, 0.0, 0.0, 0, 1);
        }
        assert!(g.ground, "el jugador acaba en el suelo");
        let p0 = g.p;
        for _ in 0..60 {
            g.update(1.0 / 30.0, 0.0, 1.0, false, 0.0, 0.0, 0, 1);
        }
        assert!(((g.p[0] - p0[0]).powi(2) + (g.p[2] - p0[2]).powi(2)).sqrt() > 2.0, "camina");
        g.update(1.0 / 30.0, 0.0, 0.0, false, 0.0, 400.0, 0, 1);
        let (t, _) = g.target.expect("mira un bloque");
        g.update(1.0 / 30.0, 0.0, 0.0, false, 0.0, 0.0, 1, 1);
        assert_eq!(g.get(t[0], t[1], t[2]), AIR, "rompe");
        g.render(0, 1);
        assert!(g.fb[..(160 * 90)].iter().all(|&c| c >> 24 == 255), "dibuja todos los píxeles");
    }
}
