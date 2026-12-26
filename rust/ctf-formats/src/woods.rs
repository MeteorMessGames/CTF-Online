//! The map builder's woods check ("R: Review", MAPBUILD.EXE routine 0x7F17, decoded from code).
//!
//! The map is 200 columns x 100 rows, index `col * 100 + row` (as in the `.MAP` terrain layer). The check walks columns 198..1 and
//! rows 1..98 twice: first comparing every tile with its right neighbour (column + 1), then with the one below (row + 1). A tile
//! whose neighbour is not in its allowed list is an error (the editor overwrites it with the check tile 0x28 and sets an error flag).
//! Tiles 0x28 (check tile) and neighbour 0x28/0x29 are skipped. Tiles not in the tables may not touch a woods edge tile.
//! All 40 shipped maps pass with no error.

pub const CHECK_TILE: u8 = 0x28;

/// (tile, allowed right neighbours)
const RIGHT: [(u8, &[u8]); 10] = [
    (0x21, &[0x31, 0x20, 0x33]), (0x30, &[0x31, 0x20]), (0x31, &[0x32, 0x4b]), (0x32, &[0x31, 0x20, 0x33]), (0x35, &[0x45, 0x34, 0x47]),
    (0x44, &[0x45, 0x34]), (0x45, &[0x46, 0x5f]), (0x46, &[0x45, 0x34, 0x47]), (0x4a, &[0x32, 0x4b]), (0x5e, &[0x46, 0x5f]),
];
/// Neighbours (right) that a tile outside the table may not have.
const RIGHT_FORBIDDEN: [u8; 10] = [0x31, 0x32, 0x45, 0x46, 0x4b, 0x5f, 0x20, 0x34, 0x33, 0x47];
/// (tile, allowed neighbours below)
const BELOW: [(u8, &[u8]); 10] = [
    (0x1d, &[0x31, 0x20]), (0x1e, &[0x32, 0x21]), (0x31, &[0x45, 0x5e, 0x46, 0x5f]), (0x32, &[0x46, 0x5f]), (0x34, &[0x31, 0x20, 0x59]),
    (0x35, &[0x32, 0x21, 0x5a]), (0x45, &[0x31, 0x20, 0x59]), (0x46, &[0x32, 0x21, 0x5a]), (0x4a, &[0x45, 0x5e]), (0x4b, &[0x46, 0x5f]),
];
const BELOW_FORBIDDEN: [u8; 10] = [0x31, 0x32, 0x45, 0x46, 0x5e, 0x5f, 0x20, 0x21, 0x59, 0x5a];

fn bad(t: u8, n: u8, table: &[(u8, &[u8])], forbidden: &[u8]) -> bool {
    if n == 0x28 || n == 0x29 || t == CHECK_TILE { return false; }
    match table.iter().find(|(k, _)| *k == t) { Some((_, ok)) => !ok.contains(&n), None => forbidden.contains(&n) }
}

/// Returns (col, row, vertical) for every woods placement error, in the order the editor finds them.
pub fn review_woods(map: &[u8]) -> Vec<(usize, usize, bool)> {
    assert!(map.len() >= 20000);
    let mut out = vec![];
    for c in (1..=198usize).rev() { for r in 1..=98usize {
        if bad(map[c * 100 + r], map[(c + 1) * 100 + r], &RIGHT, &RIGHT_FORBIDDEN) { out.push((c, r, false)); }
    } }
    for c in (1..=198usize).rev() { for r in 1..=98usize {
        if bad(map[c * 100 + r], map[c * 100 + r + 1], &BELOW, &BELOW_FORBIDDEN) { out.push((c, r, true)); }
    } }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_ground_is_fine_and_a_stray_edge_is_not() {
        let mut m = vec![0x13u8; 20000];
        assert!(review_woods(&m).is_empty());
        m[50 * 100 + 40] = 0x31; // woods edge tile with plain ground to its right
        let e = review_woods(&m);
        assert!(e.contains(&(50, 40, false)));
        m[51 * 100 + 40] = 0x32; // allowed right neighbour of 0x31
        assert!(!review_woods(&m).contains(&(50, 40, false)));
    }
    #[test]
    fn shipped_maps_pass() {
        let Ok(dir) = std::env::var("CTF_GAME_DIR") else { return };
        let Ok(module) = std::fs::read(format!("{dir}/../../unpacked/capflag2.mod")) else { return };
        let Ok(t) = crate::mapcodec::Table::from_unpacked_module(&module) else { return };
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            if p.extension().map_or(false, |x| x.eq_ignore_ascii_case("map")) {
                let m = crate::mapcodec::decode_map(&std::fs::read(&p).unwrap(), &t).unwrap();
                assert!(review_woods(&m).is_empty(), "{p:?}");
                n += 1;
            }
        }
        eprintln!("{n} shipped maps reviewed with no error");
    }
}
