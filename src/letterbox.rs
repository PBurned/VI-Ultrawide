//! `disable_letterbox`: cutscenes without black bars.
//!
//! From the screen's shape and the cutscene's the game works out how much of the screen the bars take, (at the sides, at the
//! top and bottom), times how far they are in (+0x1914942: vmulps xmm0, xmm2, xmm0), and keeps it in a global (+0x98c16d8).
//! With vxorps xmm0, xmm2, xmm2 in that place both are always 0. The place is LMB's (its LARP_NO_LETTERBOX).
use crate::options::Options;
use crate::patches::{Patch, Read, differing, hex, offsets, peek, write};

const SIZE: usize = 0x1914942;
/// The code around it, to know the place by: vmovsd xmm2, [..] before, vmovlps [+0x98c16d8], xmm0 after.
const AROUND: [(usize, &str); 2] = [(0x1914932, "c5fb101592cdfa07"), (0x1914946, "c5f813058acdfa07")];

fn patch() -> Patch {
    (SIZE, hex("c5e859c0"), hex("c5e857c2"))
}

/// What is to be written: nothing if the host did it already. Err: the places where the game's code is another.
fn list(read: Read) -> Result<Vec<Patch>, Vec<usize>> {
    let (at, old, new) = patch();
    let done = read(at, new.len()).as_ref() == Some(&new);
    let mut all: Vec<Patch> = AROUND.iter().map(|(at, b)| (*at, hex(b), vec![])).collect();
    if !done { all.push((at, old.clone(), new.clone())) }
    let bad = differing(&all, read);
    if !bad.is_empty() { return Err(bad) }
    Ok(if done { vec![] } else { vec![(at, old, new)] })
}

/// Err: as `patches::ui_box`.
pub fn remove(base: usize, o: &Options) -> Result<(), Vec<usize>> {
    if !o.disable_letterbox { return Ok(()) }
    write(base, &list(&|rva, n| peek(base + rva, n))?);
    eprintln!("uw: cutscenes: no black bars");
    Ok(())
}

pub fn remove_or_say(base: usize, o: &Options) {
    if let Err(bad) = remove(base, o) {
        eprintln!("uw: game code differs at {}; cutscenes keep their black bars", offsets(&bad));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: usize = AROUND[0].0;

    fn game() -> Vec<u8> {
        let mut g = vec![0x90; 0x20];
        let (at, old, _) = patch();
        for (at, b) in AROUND.map(|(at, b)| (at, hex(b))).into_iter().chain([(at, old)]) {
            g[at - START..][..b.len()].copy_from_slice(&b);
        }
        g
    }

    fn list_of(g: &[u8]) -> Result<Vec<Patch>, Vec<usize>> {
        list(&|at, n| g.get(at - START..at - START + n).map(<[u8]>::to_vec))
    }

    #[test]
    fn only_the_known_code_is_changed_and_only_once() {
        let mut g = game();
        assert_eq!(list_of(&g), Ok(vec![patch()]));
        g[SIZE - START..][..4].copy_from_slice(&patch().2);
        assert_eq!(list_of(&g), Ok(vec![]), "the host did it");
        g[SIZE - START] ^= 1;
        assert_eq!(list_of(&g), Err(vec![SIZE]));
        let mut g = game();
        g[AROUND[1].0 - START] ^= 1;
        assert_eq!(list_of(&g), Err(vec![AROUND[1].0]));
    }

    #[test]
    fn place_is_apart_from_the_others() {
        let at = 0xC000000;
        for p in crate::ui_box::patches(at, true).iter().chain(&crate::ui_box::patches(at, false)).chain(&crate::scope::patches(at)) {
            assert!(p.0 + p.1.len() <= SIZE || SIZE + 4 <= p.0, "{:#x}", p.0);
        }
    }

    /// UW_HOST_EXE=tequila.exe (native): the place is as expected there.
    #[test]
    fn fits_its_program() {
        let Ok(path) = std::env::var("UW_HOST_EXE") else { return };
        let f = std::fs::read(path).unwrap();
        let n = |at: usize| u32::from_le_bytes(f[at..at + 4].try_into().unwrap()) as usize;
        let pe = n(0x3c);
        let table = pe + 24 + u16::from_le_bytes([f[pe + 20], f[pe + 21]]) as usize;
        let read = |rva: usize, len: usize| (0..f[pe + 6] as usize).map(|i| table + 40 * i).find_map(|s| {
            let (va, size, raw) = (n(s + 12), n(s + 16), n(s + 20));
            (rva >= va && rva + len <= va + size).then(|| f[raw + rva - va..][..len].to_vec())
        });
        assert_eq!(list(&read), Ok(vec![patch()]));
    }
}
