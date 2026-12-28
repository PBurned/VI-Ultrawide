//! `ui_16x9`: the HUD and menus in the centred 16:9 part of a wider picture, whoever made the picture wide (this mod, or
//! a host with ultrawide of its own: Darner, Tequila).
//!
//! The game lays its HUD and menus out in "safe zone boxes": UISafeZoneBox's arrange (+0x5c61a0) insets its children from
//! the edges of the whole UI by W * (1 - safe zone x) / 2. The box is given the 16:9 part instead: the inset becomes
//! (W - min(W, H * 16/9) * safe zone x) / 2, so the in-game Safe Zone slider keeps its meaning inside it. What
//! belongs to a place in the world (markers, prompts at doors) is not laid out by such a box and stays where it belongs.
use crate::patches::{Asm, Patch, f32b, hex, rel};

const BOX_INSET: (usize, &str) = (0x5C6269, "c5fa5c8ff0010000"); // vsubss xmm1, xmm0, [rdi+0x1f0]: 1 - safe zone x
const BOX_SCALE: (usize, &str) = (0x5C6279, "c5ba59c9"); // vmulss xmm1, xmm8, xmm1: times W (xmm8; xmm9 = H)

/// The pause menu's sidebar is not in such a box: it is column 0 (1088 px) of a grid as wide as the UI, holding a backdrop and the
/// contents. The function that gives a widget its place in its parent (+0xb454a0: rcx widget, rdx its x, y, width, height)
/// moves the contents to the 16:9 part and widens the backdrop by as much, so it still begins at the screen's edge.
const PLACE: (usize, &str) = (0xB454B4, "4889cf4989d6"); // mov rdi, rcx; mov r14, rdx
/// Names (hashes) of widgets: at +0x13c the film's they belong to, at +0x134 their own.
const PAUSE_FILM: u32 = 0x067F_A8F3;
const SIDEBAR_BACKDROP: u32 = 0x8079_B4E1;
const SIDEBAR_CONTENTS: u32 = 0xDE87_BB8C;

/// The pause map is a 3D picture put on the UI in one draw, with two films (blips, player, route) over it, all as wide as
/// the UI. A 16:9 map shows the same as the middle of the wide one, so it is cut there: the camera and the cursor, which the
/// hosts patch, stay as they are. The menu's background shows beside it.
/// At MAP_SIZE rdi is the map (its width at +0x19a34) and xmm6 the picture's size; the share to leave out on each side is
/// kept where the draw's rectangle goes later (rsp+0x180, which rsi holds at MAP_RECT; x, y, width, height of the screen).
const MAP_SIZE: (usize, &str) = (0x2A65572, "c5c85cc7c744243c00000000"); // vsubps xmm0, xmm6, xmm7; mov [rsp+0x3c], 0
const MAP_RECT: (usize, &str) = (0x2A6585F, "c5f057c9c5e9efd2"); // xmm1 = x = 0; xmm2 = y = 0; xmm3 = width = 1
const MAP_DRAW: (usize, &str) = (0x2A6587F, "e8fc6e55fe"); // call DRAW_RECT
/// Draws a rectangle (rdx) with the whole of a picture on it: the places in the picture of its four corners are here.
const DRAW_RECT: usize = 0xFBC780;
const CORNERS: [(usize, &str); 4] = [
    (0xFBC970, "c5fa100d60a50005"),   // right top: vmovss xmm1, [1.0]
    (0xFBC9EC, "48c7411000000000"),   // left top: mov qword [rcx+0x10], 0
    (0xFBCA1F, "c4e2791805b0a40005"), // right bottom: vbroadcastss xmm0, [1.0]
    (0xFBCA74, "c5fb100544d11905"),   // left bottom: vmovsd xmm0, [0.0, 1.0]
];
const ONE: usize = 0x5FC6ED8;
const ZERO_ONE: usize = 0x6159BC0;
/// Where a film's viewport is made from its size (rdx: left, top, w, h at +8, scissor at +0x18, flags at +0x28, 4 = use it).
const FILM_VIEW: (usize, &str) = (0x13CBB2C, "c5f9d64210"); // vmovq [rdx+0x10], xmm0; rsi the film's wrapper
/// The name (hash) of the map's two films.
const MAP_FILM: u32 = 0x3D88_F3F5;
const UI_WIDTH: usize = 0x92D7924;

/// Bytes of code this needs within rel32 reach of the game.
pub const MEM: usize = 0x1000;

fn name(n: u32) -> String {
    n.to_le_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

/// A jump from a place in the game to the end of what is there of our code.
fn hook(a: &Asm, (site, bytes): (usize, &str)) -> Patch {
    let mut j = vec![0xe9];
    j.extend(rel(a.at + a.c.len(), site + 5));
    j.resize(bytes.len() / 2, 0x90);
    (site, hex(bytes), j)
}

pub fn patches(at: usize, map_wide: bool) -> Vec<Patch> {
    let mut a = Asm::new(at);
    let mut hooks = vec![];
    hooks.push(hook(&a, BOX_INSET));
    a.j("c5b2590d", "wide") // vmulss xmm1, xmm9, [16/9]
        .b("c4c1725dc8") // vminss xmm1, xmm1, xmm8
        .b("c5f2598ff0010000") // vmulss xmm1, xmm1, [rdi+0x1f0]
        .b("c5ba5cc9") // vsubss xmm1, xmm8, xmm1: both insets together
        .b("e9").to(BOX_INSET.0 + 8);

    hooks.push(hook(&a, PLACE));
    a.b(PLACE.1)
        .b("81b93c010000").b(&name(PAUSE_FILM)).j("0f85", "placed") // cmp [rcx+0x13c], film; jne
        .j("4c8d1d", "rect0") // lea r11, [rect0]
        .b("81b934010000").b(&name(SIDEBAR_BACKDROP)).j("0f84", "sidebar")
        .j("4c8d1d", "rect1")
        .b("81b934010000").b(&name(SIDEBAR_CONTENTS)).j("0f85", "placed")
        .l("sidebar")
        .b("488b4170").b("4885c0").j("0f84", "placed") // rax = the grid
        .b("c5fa1080a4000000").j("c5fa5905", "wide") // xmm0 = its height * 16/9
        .b("c5fa1088a0000000").b("c5f25cc0").j("c5fa5905", "half") // xmm0 = (its width - xmm0) / 2
        .b("c5f057c9").b("c5f82ec1").j("0f86", "placed") // not wider than 16:9
        .b("c5f8100a").b("c4c178110b").b("4d89de") // [r11] = the place; r14 = r11
        .b("81b934010000").b(&name(SIDEBAR_CONTENTS)).j("0f84", "contents")
        .b("c4c17a584608").b("c4c17a114608").j("e9", "placed") // width += xmm0
        .l("contents").b("c4c17a5806").b("c4c17a1106") // x += xmm0
        .l("placed").b("e9").to(PLACE.0 + 6);

    if !map_wide {
        hooks.push(hook(&a, MAP_SIZE));
        a.b("c5f857c0").b("c5fa11842480010000") // [rsp+0x180] = 0: the whole picture
            .b("c5fa10af349a0100").b("c5d258ed") // xmm5 = twice the map's width: the radar's is a small part of the UI's
            .b("c5fa2a05").to(UI_WIDTH).b("c5f82ee8").j("0f86", "size").b("c5f857c0")
            .b("c5fa16ee").j("c5d2592d", "wide").b("c5ca5ced").j("c5d2592d", "half") // xmm5 = (width - height * 16/9) / 2
            .b("c5f82ee8").j("0f86", "size")
            .b("c5d25eee").b("c5fa11ac2480010000") // [rsp+0x180] = xmm5 / width
            .l("size").b(MAP_SIZE.1).b("e9").to(MAP_SIZE.0 + 12);
        hooks.push(hook(&a, MAP_RECT));
        a.b("c5fa100e").b("c5e25cd9").b("c5e25cd9") // xmm1 = x = [rsi]; xmm3 = 1 - 2x
            .b("c5e9efd2").b("e9").to(MAP_RECT.0 + 8);
        // Narrower: the corners of the picture for this thread are the ones at uv0..uv3 while the rectangle is drawn.
        let draw = rel(a.at + a.c.len(), MAP_DRAW.0 + 5);
        hooks.push((MAP_DRAW.0, hex(MAP_DRAW.1), [vec![0xe8], draw.to_vec()].concat()));
        a.b("833a00").b("0f84").to(DRAW_RECT) // cmp dword [rdx], 0; je
            .b("c5fa1002").j("c5fa1105", "uv1").j("c5fa1105", "uv3")
            .j("c5fa100d", "one").b("c5f25cc8").j("c5fa110d", "uv0").j("c5fa110d", "uv2")
            .b("658b042548000000").j("8905", "thread") // [thread] = this thread's id
            .b("4883ec28").b("e8").to(DRAW_RECT).b("4883c428")
            .b("31c0").j("8905", "thread").b("c3");
        const IDS: [(&str, &str); 4] = [("uv0", "corner0"), ("uv1", "corner1"), ("uv2", "corner2"), ("uv3", "corner3")];
        for (i, (corner, (uv, whole))) in CORNERS.into_iter().zip(IDS).enumerate() {
            hooks.push(hook(&a, corner));
            let back = corner.0 + corner.1.len() / 2;
            if i == 1 {
                a.b(corner.1).b("658b042548000000").j("3b05", "thread").j("0f85", whole)
                    .j("488b05", uv).b("48894110").l(whole).b("e9").to(back);
                continue;
            }
            a.b("658b0c2548000000").j("3b0d", "thread").j("0f85", whole) // ecx is loaded anew behind each place
                .j(if i == 0 { "c5fb100d" } else { "c5fb1005" }, uv).b("e9").to(back)
                .l(whole).b(["c5fa100d", "", "c4e2791805", "c5fb1005"][i]).to(if i == 3 { ZERO_ONE } else { ONE }).b("e9").to(back);
        }
        hooks.push(hook(&a, FILM_VIEW));
        a.b(FILM_VIEW.1)
            .b("488b86b0000000").b("4885c0").j("0f84", "film") // rax = the film's name
            .b("8138").b(&name(MAP_FILM)).j("0f85", "film")
            .b("8b4214").b("c1e004").b("41b809000000").b("52").b("99").b("41f7f8").b("5a") // eax = height * 16 / 9
            .b("448b4210").b("4129c0").j("0f8e", "film").b("41d1f8") // r8d = (width - eax) / 2
            .b("44034208").b("44894218").b("448b420c").b("4489421c") // scissor: left, top
            .b("894220").b("448b4214").b("44894224").b("834a2804") // width, height; use it
            .l("film").b("e9").to(FILM_VIEW.0 + 5);
    }
    for (l, v) in [("wide", 16.0 / 9.0), ("half", 0.5), ("one", 1.0)] {
        a.l(l).c.extend(f32b(v));
    }
    a.l("thread").d(0);
    for (l, y) in [("uv0", 0.0), ("uv1", 0.0), ("uv2", 1.0), ("uv3", 1.0)] {
        a.l(l).d(0).c.extend(f32b(y));
    }
    a.l("rect0").c.extend([0; 16]);
    a.l("rect1").c.extend([0; 16]);
    a.resolve();
    assert!(a.c.len() <= MEM);
    let mut p: Vec<Patch> = vec![(at, vec![0; a.c.len()], a.c)];
    p.extend(hooks);
    p.push((BOX_SCALE.0, hex(BOX_SCALE.1), vec![0x90; 4]));
    p
}

#[cfg(test)]
mod tests {
    use super::patches;
    const AT: usize = 0xC000000;

    /// (place, length) of what Darner and Tequila change themselves; they refuse to start where that is not as in the original.
    const HOSTS: [(usize, usize); 26] = [
        (0x32BE289, 16), (0x13CC090, 16), (0x2324701, 16), (0x2324714, 16), (0x232474A, 16), (0x2322FEC, 16), (0x23240FA, 16), (0x2324356, 16),
        (0x2324F1D, 16), (0x232415D, 16), (0x615C100, 16), (0x13CBCA0, 16), (0x12A5002, 16), (0x13CC16F, 16), (0x590C90, 16), (0xACA563, 16),
        (0x2A60E7D, 16), (0x1833EA0, 16), (0x2A7D60B, 16), (0x2A7D664, 16), (0x2A7D822, 12), (0x2A7D82E, 16), (0x22C76D2, 16), (0x31A7DC, 16),
        (0x1EDBA18, 16), (0x13CBB37, 1),
    ];

    fn meet(a: (usize, usize), b: (usize, usize)) -> bool {
        a.0 < b.0 + b.1 && b.0 < a.0 + a.1
    }

    #[test]
    fn places_are_apart_and_keep_their_length() {
        for wide in [false, true] {
            let p = patches(AT, wide);
            assert!(p[0].0 == AT && p[0].2.len() <= super::MEM);
            for (i, (at, old, new)) in p.iter().enumerate().skip(1) {
                assert_eq!(old.len(), new.len(), "{at:#x}");
                assert!(old != new, "{at:#x}");
                let here = (*at, old.len());
                assert!(p[1..i].iter().all(|q| !meet(here, (q.0, q.1.len()))), "{at:#x} twice");
                assert!(HOSTS.iter().all(|h| !meet(here, *h)), "{at:#x} is a host's");
            }
        }
    }

    #[test]
    fn a_wide_map_leaves_the_map_alone() {
        let at = |wide| patches(AT, wide).iter().map(|p| p.0).collect::<Vec<_>>();
        let (cut, wide) = (at(false), at(true));
        assert!(wide.iter().all(|p| cut.contains(p)) && wide.len() < cut.len());
        assert!(cut.contains(&super::MAP_DRAW.0) && !wide.contains(&super::MAP_DRAW.0));
        assert!(super::CORNERS.iter().all(|c| !wide.contains(&c.0)));
    }

    /// Jumps and calls out of the game's code land in the part that is ours.
    #[test]
    fn jumps_land_in_our_memory() {
        let p = patches(AT, false);
        for (at, _, new) in p[1..].iter().filter(|p| [0xe8, 0xe9].contains(&p.2[0])) {
            let to = at + 5 + i32::from_le_bytes(new[1..5].try_into().unwrap()) as usize;
            assert!((AT..AT + p[0].2.len()).contains(&to), "{at:#x} -> {to:#x}");
        }
    }

    /// UW_DUMP=file: every patch as text, for a disassembler.
    #[test]
    fn dump() {
        let Ok(to) = std::env::var("UW_DUMP") else { return };
        let h = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let text: String = patches(AT, false).iter().map(|(at, old, new)| format!("{at:x} {} {}\n", h(old), h(new))).collect();
        std::fs::write(to, text).unwrap();
    }
}
