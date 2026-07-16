//! Gray-Scott reaction-diffusion core, compiled to WebAssembly.
//!
//! This crate is a raw `cdylib` (no wasm-bindgen) so the produced module exports
//! plain C-ABI functions plus `memory`, matching the AssemblyScript module that
//! ships embedded in `reaction-diffusion.html`. Build it and the resulting
//! `reaction.wasm` is a drop-in replacement — the page's JS loader works unchanged.
//!
//! Build:
//!   rustup target add wasm32-unknown-unknown
//!   cargo build --release --target wasm32-unknown-unknown
//!   -> target/wasm32-unknown-unknown/release/reaction.wasm
//!
//! Exported ABI (all values f32/i32; single-threaded):
//!   init(w,h)                          allocate buffers + seed initial state
//!   reset()                            re-seed without reallocating
//!   set_params(feed,kill,dA,dB,dt)     reaction/diffusion parameters
//!   step(iters)                        advance the simulation
//!   seed(cx,cy,r,amount)               paint V inside a disc (mouse)
//!   render(style)                      write RGBA from the V field (0 sakura,1 ink,2 ember)
//!   rgba_ptr() -> *u8                  pointer to the RGBA output buffer
//!   u_ptr()/v_ptr() -> *f32            pointers to the live (front) U/V buffers
//!   get_width()/get_height() -> i32

#![allow(static_mut_refs)]

struct Sim {
    w: i32,
    h: i32,
    n: i32,
    feed: f32,
    kill: f32,
    da: f32,
    db: f32,
    dt: f32,
    ua: Vec<f32>,
    va: Vec<f32>,
    ub: Vec<f32>,
    vb: Vec<f32>,
    rgba: Vec<u8>,
    phase: i32, // 0 -> A holds live state, 1 -> B
}

impl Sim {
    const fn empty() -> Sim {
        Sim {
            w: 0, h: 0, n: 0,
            feed: 0.037, kill: 0.06, da: 1.0, db: 0.5, dt: 1.0,
            ua: Vec::new(), va: Vec::new(), ub: Vec::new(), vb: Vec::new(),
            rgba: Vec::new(),
            phase: 0,
        }
    }
}

static mut SIM: Sim = Sim::empty();

#[inline]
fn sim() -> &'static mut Sim {
    // single-threaded wasm; access the global through a raw pointer to avoid
    // taking a reference to `static mut` directly.
    unsafe { &mut *core::ptr::addr_of_mut!(SIM) }
}

#[inline]
fn clamp01(x: f32) -> f32 {
    // ordered so NaN collapses to 0.0 (NaN >= 0.0 is false)
    if x >= 0.0 {
        if x <= 1.0 { x } else { 1.0 }
    } else {
        0.0
    }
}

fn seed_block(u: &mut [f32], v: &mut [f32], w: i32, h: i32, cx: i32, cy: i32, r: i32) {
    let mut y = cy - r;
    while y <= cy + r {
        if y >= 1 && y < h - 1 {
            let mut x = cx - r;
            while x <= cx + r {
                if x >= 1 && x < w - 1 {
                    let idx = (y * w + x) as usize;
                    u[idx] = 0.5;
                    v[idx] = 0.9;
                }
                x += 1;
            }
        }
        y += 1;
    }
}

#[no_mangle]
pub extern "C" fn init(w: i32, h: i32) {
    let s = sim();
    s.w = w;
    s.h = h;
    s.n = w * h;
    let n = (w * h) as usize;
    s.ua = vec![1.0f32; n];
    s.va = vec![0.0f32; n];
    s.ub = vec![1.0f32; n];
    s.vb = vec![0.0f32; n];
    s.rgba = vec![0u8; n * 4];
    s.phase = 0;
    reset();
}

#[no_mangle]
pub extern "C" fn reset() {
    let s = sim();
    for x in s.ua.iter_mut() { *x = 1.0; }
    for x in s.va.iter_mut() { *x = 0.0; }
    for x in s.ub.iter_mut() { *x = 1.0; }
    for x in s.vb.iter_mut() { *x = 0.0; }
    let mut r = ((s.w.min(s.h) as f32) * 0.06) as i32;
    if r < 3 { r = 3; }
    // borders are never written by step(); keeping both buffers' borders at
    // U=1/V=0 gives a stable boundary with no per-step edge copy.
    seed_block(&mut s.ua, &mut s.va, s.w, s.h, s.w / 2, s.h / 2, r);
    seed_block(&mut s.ub, &mut s.vb, s.w, s.h, s.w / 2, s.h / 2, r);
    s.phase = 0;
}

#[no_mangle]
pub extern "C" fn set_params(feed: f32, kill: f32, da: f32, db: f32, dt: f32) {
    let s = sim();
    s.feed = feed;
    s.kill = kill;
    s.da = da;
    s.db = db;
    s.dt = dt;
}

#[no_mangle]
pub extern "C" fn step(iters: i32) {
    let s = sim();
    let w = s.w;
    let h = s.h;
    let wu = w as usize;
    let (feed, kill, da, db, dt) = (s.feed, s.kill, s.da, s.db, s.dt);

    for _ in 0..iters {
        // four disjoint field borrows as raw pointers; src != dst buffers so
        // reading src while writing dst is sound.
        let (su, sv, du, dv): (*mut f32, *mut f32, *mut f32, *mut f32) = if s.phase == 0 {
            (s.ua.as_mut_ptr(), s.va.as_mut_ptr(), s.ub.as_mut_ptr(), s.vb.as_mut_ptr())
        } else {
            (s.ub.as_mut_ptr(), s.vb.as_mut_ptr(), s.ua.as_mut_ptr(), s.va.as_mut_ptr())
        };

        unsafe {
            let mut y = 1i32;
            while y < h - 1 {
                let row = (y * w) as usize;
                let mut x = 1i32;
                while x < w - 1 {
                    let idx = row + x as usize;
                    let u = *su.add(idx);
                    let v = *sv.add(idx);

                    let up = idx - wu;
                    let dn = idx + wu;
                    let lf = idx - 1;
                    let rt = idx + 1;

                    let lap_u = (*su.add(up) + *su.add(dn) + *su.add(lf) + *su.add(rt)) * 0.2
                        + (*su.add(up - 1) + *su.add(up + 1) + *su.add(dn - 1) + *su.add(dn + 1)) * 0.05
                        - u;
                    let lap_v = (*sv.add(up) + *sv.add(dn) + *sv.add(lf) + *sv.add(rt)) * 0.2
                        + (*sv.add(up - 1) + *sv.add(up + 1) + *sv.add(dn - 1) + *sv.add(dn + 1)) * 0.05
                        - v;

                    let uvv = u * v * v;
                    let nu = u + (da * lap_u - uvv + feed * (1.0 - u)) * dt;
                    let nv = v + (db * lap_v + uvv - (kill + feed) * v) * dt;

                    *du.add(idx) = clamp01(nu);
                    *dv.add(idx) = clamp01(nv);

                    x += 1;
                }
                y += 1;
            }
        }
        s.phase = 1 - s.phase;
    }
}

#[no_mangle]
pub extern "C" fn seed(cx: i32, cy: i32, r: i32, amount: f32) {
    let s = sim();
    let w = s.w;
    let h = s.h;
    let (u, v): (*mut f32, *mut f32) = if s.phase == 0 {
        (s.ua.as_mut_ptr(), s.va.as_mut_ptr())
    } else {
        (s.ub.as_mut_ptr(), s.vb.as_mut_ptr())
    };
    let r2 = r * r;
    unsafe {
        let mut y = cy - r;
        while y <= cy + r {
            if y >= 1 && y < h - 1 {
                let mut x = cx - r;
                while x <= cx + r {
                    if x >= 1 && x < w - 1 {
                        let dx = x - cx;
                        let dy = y - cy;
                        if dx * dx + dy * dy <= r2 {
                            let idx = (y * w + x) as usize;
                            let nv = *v.add(idx) + amount;
                            *v.add(idx) = if nv > 1.0 { 1.0 } else { nv };
                            let nu = *u.add(idx) - amount * 0.5;
                            *u.add(idx) = if nu < 0.0 { 0.0 } else { nu };
                        }
                    }
                    x += 1;
                }
            }
            y += 1;
        }
    }
}

#[inline]
fn chan(a: i32, b: i32, f: f32) -> i32 {
    a + ((b - a) as f32 * f) as i32
}

#[no_mangle]
pub extern "C" fn render(style: i32) {
    let s = sim();
    let n = s.n as usize;
    let vptr: *const f32 = if s.phase == 0 { s.va.as_ptr() } else { s.vb.as_ptr() };
    let out = s.rgba.as_mut_ptr();

    unsafe {
        for i in 0..n {
            let v = *vptr.add(i);
            let mut t = v * 2.2;
            if t > 1.0 { t = 1.0; }
            if t < 0.0 { t = 0.0; }

            let (r, g, b);
            if style == 2 {
                // ember
                if t < 0.4 {
                    let f = t / 0.4;
                    r = chan(10, 140, f); g = chan(6, 30, f); b = chan(10, 40, f);
                } else if t < 0.75 {
                    let f = (t - 0.4) / 0.35;
                    r = chan(140, 230, f); g = chan(30, 90, f); b = chan(40, 50, f);
                } else {
                    let f = (t - 0.75) / 0.25;
                    r = chan(230, 255, f); g = chan(90, 210, f); b = chan(50, 120, f);
                }
            } else if style == 1 {
                // ink
                if t < 0.5 {
                    let f = t / 0.5;
                    r = chan(11, 120, f); g = chan(13, 90, f); b = chan(28, 120, f);
                } else {
                    let f = (t - 0.5) / 0.5;
                    r = chan(120, 255, f); g = chan(90, 220, f); b = chan(120, 230, f);
                }
            } else {
                // sakura (default)
                if t < 0.35 {
                    let f = t / 0.35;
                    r = chan(11, 58, f); g = chan(13, 46, f); b = chan(28, 99, f);
                } else if t < 0.65 {
                    let f = (t - 0.35) / 0.3;
                    r = chan(58, 255, f); g = chan(46, 183, f); b = chan(99, 197, f);
                } else {
                    let f = (t - 0.65) / 0.35;
                    r = chan(255, 255, f); g = chan(183, 214, f); b = chan(197, 140, f);
                }
            }

            let o = i * 4;
            *out.add(o) = r as u8;
            *out.add(o + 1) = g as u8;
            *out.add(o + 2) = b as u8;
            *out.add(o + 3) = 255;
        }
    }
}

#[no_mangle]
pub extern "C" fn rgba_ptr() -> *const u8 {
    sim().rgba.as_ptr()
}

#[no_mangle]
pub extern "C" fn u_ptr() -> *const f32 {
    let s = sim();
    if s.phase == 0 { s.ua.as_ptr() } else { s.ub.as_ptr() }
}

#[no_mangle]
pub extern "C" fn v_ptr() -> *const f32 {
    let s = sim();
    if s.phase == 0 { s.va.as_ptr() } else { s.vb.as_ptr() }
}

#[no_mangle]
pub extern "C" fn get_width() -> i32 {
    sim().w
}

#[no_mangle]
pub extern "C" fn get_height() -> i32 {
    sim().h
}
