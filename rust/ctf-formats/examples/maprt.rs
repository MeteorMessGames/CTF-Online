use ctf_formats::{lzexe, mapcodec, mapedit::Grid};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let exe = std::fs::read(format!("{}/CAPFLAG2.EXE", a[1])).unwrap();
    let t = mapcodec::Table::from_unpacked_module(&lzexe::unpack(&exe).unwrap()).unwrap();
    let (mut n, mut bad) = (0, 0);
    let mut names: Vec<_> = std::fs::read_dir(&a[1]).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("map"))).collect();
    names.sort();
    for p in names {
        let orig = std::fs::read(&p).unwrap();
        let g = Grid::from_file(&orig, &t).unwrap();
        let out = g.to_file(&t);
        let g2 = Grid::from_file(&out, &t).unwrap();
        let same_bytes = out == orig; let same_grid = (0..200).all(|c| (0..100).all(|r| g.get(c, r) == g2.get(c, r)));
        n += 1; if !same_grid || !same_bytes { bad += 1; let k = orig.iter().zip(out.iter()).position(|(x, y)| x != y); println!("{}: bytes_equal={} grid_equal={} orig {} new {} first diff {:?}", p.display(), same_bytes, same_grid, orig.len(), out.len(), k); }
    }
    println!("{n} maps, {bad} differ");
}
