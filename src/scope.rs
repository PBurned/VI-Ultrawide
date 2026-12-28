//! `scope_16x9`: binoculars and scopes without the rainbow streaks at the sides of a wider picture.
//!
//! The view through a lens is bent by one full screen pass (+0x29009a0, PS_LensDistortion_69cf700d). It takes a pixel to a
//! place on the lens, x' = (x - 0.5) * (width / height) / 1.1 + 0.5 and y' = (y - 0.5) * 1.1 + 0.5 (after a zoom of 2/3),
//! bends it, and clamps to 0..1 both before and after. Past a clamp red, green and blue each repeat a column of their own:
//! coloured streaks. At 21:9 that is the outer 20% of each side; even at 16:9 it is 10%, and more on one side while the view
//! moves, as that moves the middle of the lens. Top and bottom never get there, thanks to their fixed 1.1.
//! The pass gets width and height as (1/w, 1/h) and uses nothing but their ratio, so past 16:9 it is given a ratio of
//! 1.1 * 1.1: the sides then have the very sums of top and bottom, and their room. The picture still fills the screen.
//! At 16:9 and narrower nothing changes.
use crate::patches::{Asm, Patch, f32b};
use crate::ui_box::hook;

/// The pass' constants: xmm6 = 1, xmm9 = (w, h) of the picture. vdivps xmm0, xmm6, xmm9; vmovlps [rsp+0x188], xmm0
const LENS: (usize, &str) = (0x2901DF8, "c4c1485ec1c5f813842488010000");
/// The same sum on the CPU (+0x28ff330), for places on the screen seen through the lens: rdi = (1/w, 1/h).
/// vmovsd xmm1, [rdi]; lea rdi, [rsp+0x60]
const POINT: (usize, &str) = (0x28FF3F7, "c5fb100f488d7c2460");

/// Pictures wider than this get the ratio `LENS_RATIO`. A little over 16:9, for sizes such as 1366x768.
const WIDE: f32 = 1.79;
const LENS_RATIO: f32 = 1.1 * 1.1;

/// Bytes of code this needs within rel32 reach of the game.
pub const MEM: usize = 0x1000;

pub fn patches(at: usize) -> Vec<Patch> {
    let mut a = Asm::new(at);
    let lens = hook(&a, LENS);
    a.b("c4c1485ec1")
        .b("c5fa16c8").j("c5f2590d", "wide").b("c5f82ec1").j("0f83", "lens") // 1/w >= 1/h / WIDE: as it is; xmm1 is free here
        .b("c5fa16c8").j("c5f2590d", "ratio").b("c5fa10c1") // xmm0.x = 1/h / LENS_RATIO
        .l("lens").b("c5f813842488010000").b("e9").to(LENS.0 + LENS.1.len() / 2);
    let point = hook(&a, POINT);
    a.b("c5fb100f")
        .b("c5fa16e1").j("c5da5925", "wide").b("c5f82ecc").j("0f83", "point") // the same with xmm1, by way of xmm4
        .b("c5fa16e1").j("c5da5925", "ratio").b("c5f210cc")
        .l("point").b("488d7c2460").b("e9").to(POINT.0 + POINT.1.len() / 2);
    a.l("wide").c.extend(f32b(1.0 / WIDE as f64));
    a.l("ratio").c.extend(f32b(1.0 / LENS_RATIO as f64));
    a.resolve();
    assert!(a.c.len() <= MEM);
    vec![(at, vec![0; a.c.len()], a.c), lens, point]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::VirtualAlloc;

    const AT: usize = 0x2910000;

    /// The patches in memory of their own, each place followed by a `ret`, so that they run for real.
    fn game() -> *mut u8 {
        let g = unsafe { VirtualAlloc(std::ptr::null_mut(), AT + MEM, 0x3000, 0x40) } as *mut u8;
        assert!(!g.is_null());
        let put = |at: usize, b: &[u8]| unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), g.add(at), b.len()) };
        for (at, old, new) in patches(AT) {
            assert_eq!(old.len(), new.len(), "{at:#x}");
            put(at, &new);
        }
        for (at, bytes) in [LENS, POINT] { put(at + bytes.len() / 2, &[0xc3]) }
        g
    }

    /// What the shader and the CPU's sum are given for a picture of this size.
    fn given(g: *mut u8, w: f32, h: f32) -> [[f32; 2]; 2] {
        let (one, size, inverse) = ([1f32; 4], [w, h, 1.0, 1.0], [1.0 / w, 1.0 / h]);
        let (mut lens, mut point) = (0u64, 0u64);
        unsafe {
            std::arch::asm!("sub rsp, 0x200", "call {at}", "mov {out}, [rsp + 0x180]", "add rsp, 0x200", at = in(reg) g.add(LENS.0), out = out(reg) lens,
                in("xmm6") std::arch::x86_64::_mm_loadu_ps(one.as_ptr()), in("xmm9") std::arch::x86_64::_mm_loadu_ps(size.as_ptr()),
                out("xmm0") _, out("xmm1") _);
            std::arch::asm!("call {at}", "movq {out}, xmm1", at = in(reg) g.add(POINT.0), out = out(reg) point,
                inout("rdi") inverse.as_ptr() => _, out("xmm1") _, out("xmm4") _);
        }
        [lens, point].map(|v| [f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32)])
    }

    #[test]
    fn only_a_wide_picture_gets_the_lens_ratio() {
        let g = game();
        for (w, h) in [(3440.0, 1440.0), (2560.0, 1080.0), (5120.0, 1440.0), (7680.0, 1080.0), (2560.0, 1440.0), (3840.0, 2160.0), (1920.0, 1200.0), (1440.0, 1080.0), (1366.0, 768.0)] {
            for [x, y] in given(g, w, h) {
                assert_eq!(y, 1.0 / h, "{w}x{h}: the height is as it was");
                let (got, want) = (y / x, if w / h > WIDE { LENS_RATIO } else { w / h });
                assert!((got - want).abs() < 1e-5, "{w}x{h}: {got}, not {want}");
                if w / h < WIDE { assert_eq!(x, 1.0 / w, "{w}x{h}: nothing changes") }
            }
        }
    }

    /// The shader's sums along the middle row: does any pixel reach a clamp, with the lens' middle moved by `c`?
    fn streaks(ratio: f32, c: f32) -> bool {
        let a = ratio / 1.1;
        (0..=1000).any(|i| {
            let p = (i as f32 / 1000.0 - 0.5) * 0.6667 * a;
            let d = p - c;
            let red = c + d * (1.0 + 0.75 * (d / 0.9).powi(2));
            let r2 = (red / 0.9).powi(2);
            let blue = red * (1.0 + r2 * (0.075 + r2.sqrt()));
            p.abs() > 0.5 || red.abs() > 0.5 || blue.abs() > 0.5 * a
        })
    }

    #[test]
    fn no_streaks_while_the_view_moves() {
        assert!(streaks(3440.0 / 1440.0, 0.0) && streaks(16.0 / 9.0, 0.0));
        for c in [-0.1, -0.03, 0.0, 0.03, 0.1] { assert!(!streaks(LENS_RATIO, c), "{c}") }
    }

    #[test]
    fn places_are_apart_from_the_ui_s() {
        for q in &crate::ui_box::patches(AT, false)[1..] {
            for p in &patches(AT)[1..] {
                assert!(p.0 + p.1.len() <= q.0 || q.0 + q.1.len() <= p.0, "{:#x}", p.0);
            }
        }
    }
}
