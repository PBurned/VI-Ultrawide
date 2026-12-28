//! LMB (LarpMoreBetter) 0.9 and later: a native port whose interface (HUD, menus, map) is always a 3840x2160 canvas, laid
//! over the wide picture by its presenter. A canvas of exactly 16:9 is shown in the middle, any other fills the screen.
//! The canvas gets the screen's shape here, so the interface fills the screen; with `ui_16x9` ui_box.rs then keeps all but the
//! map in 16:9. Only when the map is to be 16:9 as well is LMB's own canvas right as it is.
//!
//! LMB keeps such sizes in cells in a section of its own, `.nvbc`: a header (magic, at +0x18 the number of cells), then from
//! +0x40 on 32 bytes each: name (16), value (8), limit (8). It fills them, loads the mods, and only then starts the game.
use crate::options::Options;
use crate::patches::*;
use crate::ui_box::hook;

const MAGIC: &[u8] = b"NVIBC001";
const CANVAS: (u32, u32) = (3840, 2160);

/// Our code: the cursor's part, the full-screen dialogs', the loading screens', the action picker's.
const MEM: usize = 0x1000;
const DIALOGS: usize = 0x400;
const LOADING: usize = 0x600;
const PICKER: usize = 0x800;

/// (place, value) of a cell.
fn cell(read: Read, name: &str) -> Option<(usize, u64)> {
    let u32_at = |rva: usize| Some(u32::from_le_bytes(read(rva, 4)?.try_into().ok()?) as usize);
    let pe = u32_at(0x3c)?;
    let head = read(pe + 4, 20)?;
    let count = u16::from_le_bytes([head[2], head[3]]) as usize;
    let table = pe + 24 + u16::from_le_bytes([head[16], head[17]]) as usize;
    let section = (0..count.min(64)).map(|i| table + 40 * i).find(|at| read(*at, 8).is_some_and(|n| n == b".nvbc\0\0\0"))?;
    let at = u32_at(section + 12)?;
    if read(at, 8)? != MAGIC { return None }
    let mut wanted = name.as_bytes().to_vec();
    wanted.resize(16, 0);
    (0..u32_at(at + 0x18)?.min(256)).map(|i| at + 0x40 + 32 * i).find_map(|c| {
        let b = read(c, 24)?;
        (b[..16] == wanted[..]).then(|| (c + 16, u64::from_le_bytes(b[16..].try_into().unwrap())))
    })
}

fn pair(v: u64) -> (u32, u32) {
    (v as u32, (v >> 32) as u32)
}

/// The canvas for an output: as high as LMB's, as wide as the output's shape asks. None: not wider than 16:9.
fn canvas((w, h): (u32, u32)) -> Option<(u32, u32)> {
    if h == 0 || w as u64 * 9 <= h as u64 * 16 { return None }
    let wide = (CANVAS.1 as f64 * w as f64 / h as f64 / 2.0).round() as u32 * 2;
    (wide > CANVAS.0).then_some((wide, CANVAS.1))
}

/// Bytes of a canvas's two buffers, in tiles of 128x128 as LMB counts them for its pools.
fn buffers((w, h): (u32, u32)) -> u64 {
    w.div_ceil(128) as u64 * h.div_ceil(128) as u64 * 0x20000
}

/// The map's cursor ring lives in a 3840 wide stage in the middle of the canvas, its place (+0x140) is of the canvas: the ring
/// was off by the stage's margin. It is kept in the stage's px, and every reader gets the canvas's.
fn cursor(at: usize, margin: f64) -> Vec<Patch> {
    let mut a = Asm::new(at);
    let mut p = vec![hook(&a, CURSOR_X)];
    a.b("c5fa100b").j("c5f25c0d", "margin").b("488db740010000").b("e9").to(CURSOR_X.0 + 11); // xmm1 = [rbx] - margin
    p.push(hook(&a, CURSOR_DRAW));
    a.b("c5fb1006").j("c5f85805", "margin").b("488d542440c5f82902").b("e9").to(CURSOR_DRAW.0 + 13);
    for (site, bytes, xmm, _) in CURSOR_READS {
        p.push(hook(&a, (site, bytes)));
        a.b(bytes).j(if xmm == 0 { "c5f85805" } else { "c5c85835" }, "margin").b("e9").to(site + 8);
    }
    a.l("margin").c.extend(f32b(margin));
    a.c.extend([0; 12]);
    a.resolve();
    assert!(a.c.len() <= DIALOGS);
    p.insert(0, (at, vec![0; a.c.len()], a.c));
    p
}

/// Whether any of the interface goes past the middle 16:9.
fn wanted(ui_16x9: bool, map_ultrawide: bool) -> bool {
    !ui_16x9 || map_ultrawide
}

fn code(at: usize, wide: u32, loading_fill: bool, ui_16x9: bool) -> Vec<Patch> {
    let mut p = cursor(at, (wide - CANVAS.0) as f64 / 2.0);
    p.extend(dialog_fit(at + DIALOGS));
    if !loading_fill { p.extend(loading_art(at + LOADING)) }
    if !ui_16x9 { p.extend(safe_area_at(at + PICKER, false)) } // else it is among ui_box.rs' patches
    p
}

/// The cells to change and the new canvas. None: not LMB, or nothing to do.
fn cells(read: Read) -> Option<(Vec<Patch>, (u32, u32))> {
    let (hud, now) = cell(read, "hud")?;
    let new = canvas(pair(cell(read, "output")?.1))?;
    if pair(now) != CANVAS { return None }
    let set = |at: usize, old: u64, new: u64| (at, old.to_le_bytes().to_vec(), new.to_le_bytes().to_vec());
    let mut p = vec![set(hud, now, new.0 as u64 | (new.1 as u64) << 32)];
    for pool in ["pool_s", "pool_x"] { // the presented pictures' memory, the canvas's among them
        let (at, size) = cell(read, pool)?;
        p.push(set(at, size, size + buffers(new) - buffers(CANVAS)));
    }
    Some((p, new))
}

pub fn widen_or_say(base: usize, o: &Options) {
    if !wanted(o.ui_16x9, o.map_ultrawide) { return }
    let read = |rva: usize, n: usize| peek(base + rva, n);
    let Some((mut list, (w, h))) = cells(&read) else { return };
    let Some(at) = alloc_near(base, &read, MEM) else {
        eprintln!("uw: LMB: no memory near the game; the interface stays 16:9");
        return;
    };
    list.extend(code(at - base, w, o.loading_fill, o.ui_16x9));
    let bad = differing(&list, &read);
    if !bad.is_empty() {
        eprintln!("uw: LMB: game code differs at {}; the interface stays 16:9", offsets(&bad));
        return;
    }
    write(base, &list);
    eprintln!("uw: LMB: the interface's canvas is {w}x{h} instead of {}x{}", CANVAS.0, CANVAS.1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_has_the_screens_shape() {
        assert_eq!(canvas((3440, 1440)), Some((5160, 2160)));
        assert_eq!(canvas((5120, 1440)), Some((7680, 2160)));
        assert_eq!(canvas((3840, 1600)), Some((5184, 2160)));
        for not_wide in [(3840, 2160), (2560, 1440), (1920, 1200), (0, 0)] { assert_eq!(canvas(not_wide), None) }
        assert_eq!(buffers(CANVAS), 0x3FC_0000); // as in LMB's own sum
    }

    #[test]
    fn only_a_16_9_map_keeps_the_canvas() {
        assert!(wanted(true, true) && wanted(false, true) && wanted(false, false));
        assert!(!wanted(true, false));
    }

    /// Our places are apart from each other and from ui_box's and scope's, and jumps land in our memory.
    #[test]
    fn places_are_apart() {
        let at = 0xC000000;
        for ui_16x9 in [true, false] {
            let own = code(at, 5160, false, ui_16x9);
            let mut others = crate::scope::patches(0xE000000);
            if ui_16x9 { others.extend(crate::ui_box::patches(0xD000000, true)) }
            for (i, (a, old, new)) in own.iter().enumerate() {
                assert_eq!(old.len(), new.len());
                assert!(own[..i].iter().chain(&others).all(|q| a + old.len() <= q.0 || q.0 + q.1.len() <= *a), "{a:#x}");
                if *a < at {
                    let to = a + 5 + i32::from_le_bytes(new[1..5].try_into().unwrap()) as usize;
                    assert!((at..at + MEM).contains(&to), "{a:#x} -> {to:#x}");
                } else {
                    assert!(a + new.len() <= at + MEM);
                }
            }
        }
    }

    /// UW_LMB_EXE=larp.exe: the cells are found and every place in the game is as expected.
    #[test]
    fn real_exe() {
        let Ok(path) = std::env::var("UW_LMB_EXE") else { return };
        let f = std::fs::read(path).unwrap();
        let n = |at: usize| u32::from_le_bytes(f[at..at + 4].try_into().unwrap()) as usize;
        let pe = n(0x3c);
        let count = f[pe + 6] as usize;
        let table = pe + 24 + u16::from_le_bytes([f[pe + 20], f[pe + 21]]) as usize;
        let mut image = vec![0u8; n(pe + 0x50)];
        image[..0x1000].copy_from_slice(&f[..0x1000]);
        for s in (0..count).map(|i| table + 40 * i) {
            let (va, len, raw) = (n(s + 12), n(s + 16), n(s + 20));
            let len = len.min(image.len() - va);
            image[va..va + len].copy_from_slice(&f[raw..raw + len]);
        }
        let get = |image: &[u8], name: &str| cell(&|at, n| image.get(at..at + n).map(<[u8]>::to_vec), name).unwrap();
        // As LMB fills them at 3440x1440.
        for (name, (w, h)) in [("hud", CANVAS), ("output", (3440, 1440))] {
            let at = get(&image, name).0;
            image[at..at + 8].copy_from_slice(&(w as u64 | (h as u64) << 32).to_le_bytes());
        }
        let read = |at: usize, n: usize| image.get(at..at + n).map(<[u8]>::to_vec);
        let (list, new) = cells(&read).unwrap();
        assert_eq!((list.len(), new), (3, (5160, 2160)));
        let sites: Vec<Patch> = code(0xC000000, new.0, false, false).into_iter().filter(|p| p.0 < 0xC000000).collect();
        assert_eq!(differing(&sites, &read), Vec::<usize>::new());
        assert_eq!(differing(&crate::ui_box::patches(0, true)[1..], &read), Vec::<usize>::new());
    }

    /// UW_DUMP_LMB=file: every patch as text, for a disassembler.
    #[test]
    fn dump() {
        let Ok(to) = std::env::var("UW_DUMP_LMB") else { return };
        let h = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let text: String = code(0xC000000, 5160, false, false).iter().map(|(at, _, new)| format!("{at:x} {}\n", h(new))).collect();
        std::fs::write(to, text).unwrap();
    }
}
