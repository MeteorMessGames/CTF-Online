//! Runs only when the user's own game files are present (never committed):
//!   CTF_GAME_DIR=/path/to/game  (dir with CAPFLAG2.EXE, *.MAP, optional S1.SV2/S1.MD2)
use ctf_formats::{lzexe, mapcodec, save};
use std::{env, fs, path::PathBuf};

fn game_dir() -> Option<PathBuf> {
    env::var_os("CTF_GAME_DIR").map(PathBuf::from)
}

fn table(dir: &PathBuf) -> mapcodec::Table {
    let exe = fs::read(dir.join("CAPFLAG2.EXE")).expect("CAPFLAG2.EXE");
    let module = lzexe::unpack(&exe).expect("unpack");
    mapcodec::Table::from_unpacked_module(&module).expect("table")
}

#[test]
fn all_maps_decode() {
    let Some(dir) = game_dir() else { eprintln!("skipped: CTF_GAME_DIR unset"); return };
    let t = table(&dir);
    let mut n = 0;
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|x| x.eq_ignore_ascii_case("map")).unwrap_or(false) {
            let d = fs::read(&p).unwrap();
            let m = mapcodec::decode_map(&d, &t).unwrap_or_else(|e| panic!("{:?}: {:?}", p, e));
            assert_eq!(m.len(), mapcodec::LAYER_LEN);
            n += 1;
        }
    }
    assert!(n >= 40, "expected 40 maps, got {n}");
}

#[test]
fn saves_parse_to_eof() {
    let Some(dir) = game_dir() else { return };
    let t = table(&dir);
    for name in ["S1.SV2", "S1.MD2"] {
        let Ok(d) = fs::read(dir.join(name)) else { continue };
        let s = save::parse(&d, &t).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(s.version, 33);
        assert_eq!(s.layer_a.len(), 20_000);
    }
    if let Ok(d) = fs::read(dir.join("S1.MD2")) {
        let s = save::parse(&d, &t).unwrap();
        assert_eq!(s.teams[1].name(), "blue");
        assert_eq!(s.teams[1].password(), "1234");
    }
}

#[test]
fn unpacker_matches_python_size() {
    let Some(dir) = game_dir() else { return };
    let exe = fs::read(dir.join("CAPFLAG2.EXE")).unwrap();
    let m = lzexe::unpack(&exe).unwrap();
    assert_eq!(m.len(), 362490 - 21040);
}

#[test]
fn inspect_without_table() {
    let Some(dir) = game_dir() else { return };
    let Ok(d) = fs::read(dir.join("S1.MD2")) else { return };
    let i = save::inspect(&d).unwrap();
    assert_eq!(i.version, 33);
    assert_eq!(i.team_names[1], "blue");
    assert_eq!(i.map_name, "orchard1.map");
}

#[test]
fn save_write_roundtrip() {
    let Some(dir) = game_dir() else { return };
    let t = table(&dir);
    let mut n = 0;
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext != "md2" && ext != "sv2" { continue; }
        let d = fs::read(&p).unwrap();
        let Ok(a) = save::parse(&d, &t) else { continue };
        let w = a.write();
        let b = save::parse(&w, &t).unwrap_or_else(|e| panic!("{p:?}: {e:?}"));
        assert_eq!(a.persons, b.persons);
        assert_eq!(a.extras, b.extras);
        assert_eq!(a.objects, b.objects);
        assert_eq!(a.mid, b.mid);
        assert_eq!(a.layer_a, b.layer_a);
        assert_eq!(a.layer_b, b.layer_b);
        assert_eq!(a.order, b.order);
        assert_eq!(a.settings, b.settings);
        assert_eq!(a.globals, b.globals);
        n += 1;
    }
    assert!(n > 0);
}

/// Does the token stream contain a run token longer than the original encoder emits (> 53)? Only our old encoder did.
fn has_long_run(stream: &[u8]) -> bool {
    let mut i = 0;
    while i < stream.len() {
        match stream[i] { 0..=199 => i += 1, 0xFF => i += 1, b => { if b > 253 { return true; } i += 2; } }
    }
    false
}

/// Re-encode the decoded layers of every original-written save/turn file and compare with the original's bytes.
/// Reads CTF_GAME_DIR (default samples/game) and CTF_KEEP_DIR (optional, folder of further
/// original-written files); skipped when absent. Files written by our own encoder (no pair tokens) are not expected
/// to match, so a file counts only if its layers re-encode identically or it contains none of the original's tokens.
#[test]
fn exact_encoder_matches_original_layers() {
    let dir = game_dir().unwrap_or_else(|| PathBuf::from("samples/game"));
    let Ok(exe) = fs::read(dir.join("CAPFLAG2.EXE")) else { eprintln!("skipped: no game files"); return };
    let t = mapcodec::Table::from_unpacked_module(&lzexe::unpack(&exe).expect("unpack")).expect("table");
    let mut dirs = vec![dir.clone()];
    if let Some(k) = env::var_os("CTF_KEEP_DIR") { dirs.push(PathBuf::from(k)); }
    else { dirs.push(PathBuf::from("/tmp/claude-1000/s/214170995094/scratchpad/agent_files/keep")); }
    let start = 1 + 26 + 4 + save::PERSONS * save::PERSON_LEN + save::PERSONS * save::EXTRA_LEN + 82 + 2 + save::OBJ_COUNT * save::OBJ_LEN + 32;
    let (mut layers, mut files) = (0, 0);
    for d in dirs {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd {
            let p = e.unwrap().path();
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ext != "md2" && ext != "sv2" { continue; }
            let data = fs::read(&p).unwrap();
            let Ok((a, pa)) = mapcodec::decode_layer(&data, start, &t) else { continue };
            let Ok((b, pb)) = mapcodec::decode_layer(&data, pa, &t) else { continue };
            let (ea, eb) = (mapcodec::encode_layer_exact(&a, &t), mapcodec::encode_layer_exact(&b, &t));
            // a file written by our old encoder uses no pair/doubled tokens and 54-long runs; skip those
            if has_long_run(&data[start..pb]) { eprintln!("{p:?}: written by our old encoder (54-cell runs), skipped"); continue; }
            assert_eq!(ea, data[start..pa], "{p:?} layer A");
            assert_eq!(eb, data[pa..pb], "{p:?} layer B");
            // our decoder still reads either encoder's output
            assert_eq!(mapcodec::decode_layer(&mapcodec::encode_layer(&a), 0, &t).unwrap().0, a);
            layers += 2; files += 1;
        }
    }
    eprintln!("exact encoder: {layers} layers in {files} files");
}
