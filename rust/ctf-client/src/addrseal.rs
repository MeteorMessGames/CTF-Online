//! The server address is never kept as plain text: `flag.dat` beside the program and the remembered address in the config hold it sealed
//! (ChaCha20-Poly1305). The key is put in at build time (`CTF_ADDR_KEY`, 64 hex digits, kept out of the repository), so a copy of the code or of the
//! files alone does not reveal the address. This keeps it out of plain sight; the program itself must be able to open it, so it is not secrecy against
//! someone who runs a build and watches its traffic.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use ring::rand::{SecureRandom, SystemRandom};

const TAG: &str = "CTFA1.";

fn key() -> Option<LessSafeKey> {
    let h = option_env!("CTF_ADDR_KEY")?;
    if h.len() != 64 { return None; }
    let k: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok()).collect::<Option<_>>()?;
    Some(LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &k).ok()?))
}
/// True when this build can seal and open addresses.
pub fn available() -> bool { key().is_some() }
pub fn seal(addr: &str) -> Option<String> {
    let k = key()?;
    let mut n = [0u8; 12]; SystemRandom::new().fill(&mut n).ok()?;
    let mut buf = addr.trim().as_bytes().to_vec();
    k.seal_in_place_append_tag(Nonce::assume_unique_for_key(n), Aad::empty(), &mut buf).ok()?;
    let mut out = n.to_vec(); out.extend_from_slice(&buf);
    Some(format!("{TAG}{}", URL_SAFE_NO_PAD.encode(out)))
}
pub fn open(s: &str) -> Option<String> {
    let k = key()?;
    let raw = URL_SAFE_NO_PAD.decode(s.trim().strip_prefix(TAG)?).ok()?;
    if raw.len() < 12 + 16 { return None; }
    let (n, ct) = raw.split_at(12);
    let mut buf = ct.to_vec();
    let pt = k.open_in_place(Nonce::assume_unique_for_key(n.try_into().ok()?), Aad::empty(), &mut buf).ok()?;
    String::from_utf8(pt.to_vec()).ok()
}
/// `ctf-client --seal-address <address>`: print the sealed form (for flag.dat).
pub fn cli() -> bool {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(String::as_str) != Some("--seal-address") { return false; }
    match (a.get(2), seal(a.get(2).map(String::as_str).unwrap_or(""))) {
        (Some(_), Some(s)) => println!("{s}"),
        _ => { eprintln!("this build has no address key (build with CTF_ADDR_KEY)"); std::process::exit(1); }
    }
    true
}
