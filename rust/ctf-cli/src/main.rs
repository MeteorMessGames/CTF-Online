//! ctf: command-line client for the Capture the Flag turn server.
//! Lets two people play the original game asynchronously: play your turn in DOSBox, then `submit` the .MD2 file.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{env, fs, io::Write, path::PathBuf, process::exit};

const DEFAULT_SERVER: &str = ""; // no built-in address: set CTF_SERVER or log in once with it

#[derive(Serialize, Deserialize, Default)]
struct Config {
    server: Option<String>,
    token: Option<String>,
    user: Option<String>,
}

fn cfg_path() -> PathBuf {
    let base = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).or_else(|| env::var_os("APPDATA").map(PathBuf::from)).unwrap_or_else(|| ".".into());
    base.join("ctf").join("config.json")
}
fn load() -> Config {
    fs::read(cfg_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn save(c: &Config) {
    let p = cfg_path();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, serde_json::to_vec_pretty(c).unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).ok();
    }
}
fn die(m: &str) -> ! {
    eprintln!("error: {m}");
    exit(1)
}
fn prompt_password(msg: &str) -> String {
    if let Ok(p) = env::var("CTF_PASSWORD") {
        return p;
    }
    eprint!("{msg}");
    std::io::stderr().flush().ok();
    let mut s = String::new();
    std::io::stdin().read_line(&mut s).ok();
    s.trim_end_matches(['\r', '\n']).to_string()
}

struct Api {
    base: String,
    token: Option<String>,
}
impl Api {
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let url = format!("{}/api{}", self.base.trim_end_matches('/'), path);
        let mut r = ureq::request(method, &url);
        if let Some(t) = &self.token {
            r = r.set("Authorization", &format!("Bearer {t}"));
        }
        let res = match body {
            Some(b) => r.send_json(b),
            None => r.call(),
        };
        match res {
            Ok(r) => r.into_json().unwrap_or(Value::Null),
            Err(ureq::Error::Status(code, r)) => die(&format!("server said {code}: {}", r.into_string().unwrap_or_default())),
            Err(e) => die(&format!("cannot reach server: {e}")),
        }
    }
}

fn usage() -> ! {
    eprintln!(
        "usage: ctf <command>\n  register <name>        create an account (password prompted, 8+ chars)\n  login <name>           log in\n  logout\n  games                  list your games\n  get <id> <out.MD2>     download the current turn file (turns are sent by the remake client; the server replays them)\n  inspect <file.MD2>     show what is in a turn file\n  prepare-maps <gamedir> <outdir>   (server operator) decode the original's maps for CTF_MAPS_DIR\nenv: CTF_SERVER (required the first time; remembered after login), CTF_PASSWORD (non-interactive)"
    );
    exit(2)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut cfg = load();
    let base = env::var("CTF_SERVER").ok().or(cfg.server.clone()).unwrap_or_else(|| DEFAULT_SERVER.to_string());
    let api = Api { base: base.clone(), token: cfg.token.clone() };
    let a = |i: usize| args.get(i).map(|s| s.as_str()).unwrap_or_else(|| usage());
    match a(0) {
        "register" | "login" => {
            let name = a(1);
            let pw = prompt_password("password: ");
            let v = api.call("POST", if a(0) == "register" { "/register" } else { "/login" }, Some(json!({"name": name, "password": pw})));
            cfg.token = v["token"].as_str().map(String::from);
            cfg.user = Some(name.to_string());
            cfg.server = Some(base);
            save(&cfg);
            println!("ok, logged in as {name}");
        }
        "logout" => {
            if cfg.token.is_some() {
                api.call("POST", "/logout", Some(json!({})));
            }
            cfg.token = None;
            save(&cfg);
            println!("logged out");
        }
        "games" => {
            let v = api.call("GET", "/games", None);
            for g in v.as_array().cloned().unwrap_or_default() {
                println!(
                    "#{:<4} {:>10} (blue) vs {:<10} (red)  map {:<14} turn {:<3} {}",
                    g["id"], g["blue"].as_str().unwrap_or("?"), g["red"].as_str().unwrap_or("?"), g["map"].as_str().unwrap_or("?"), g["turn_no"],
                    if g["your_turn"] == true { "<== YOUR TURN" } else { "" }
                );
            }
        }
        "new" | "submit" => die("this server checks every move by replaying it, so turns can only be sent by the remake client (ctf-client), not as bare files"),
        "get" => {
            let v = api.call("GET", &format!("/games/{}", a(1)), None);
            let b = STANDARD.decode(v["state_b64"].as_str().unwrap_or("")).unwrap_or_else(|_| die("bad data from server"));
            fs::write(a(2), &b).unwrap();
            println!("saved turn {} ({} bytes) to {}{}", v["turn_no"], b.len(), a(2), if v["your_turn"] == true { " - it is YOUR turn" } else { " - waiting for opponent" });
        }
        "inspect" => {
            let data = fs::read(a(1)).unwrap_or_else(|e| die(&format!("{}: {e}", a(1))));
            match ctf_formats::save::inspect(&data) {
                Ok(i) => println!("valid turn file: map {}, side to move {}, blue '{}', red '{}'", i.map_name, i.side, i.team_names[1], i.team_names[0]),
                Err(e) => die(&format!("not a valid turn file: {e:?}")),
            }
        }
        "prepare-maps" => {
            // operator tool: GAMEDIR OUTDIR - decode the original's .MAP files to raw terrain for the server's CTF_MAPS_DIR
            let (dir, out) = (a(1), a(2));
            let exe = fs::read(format!("{dir}/CAPFLAG2.EXE")).unwrap_or_else(|e| die(&format!("CAPFLAG2.EXE: {e}")));
            let module = ctf_formats::lzexe::unpack(&exe).unwrap_or_else(|e| die(&format!("unpack: {e:?}")));
            let table = ctf_formats::mapcodec::Table::from_unpacked_module(&module).unwrap_or_else(|e| die(&format!("table: {e:?}")));
            fs::create_dir_all(&out).unwrap();
            let mut n = 0;
            for e in fs::read_dir(&dir).unwrap().flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.to_ascii_lowercase().ends_with(".map") { continue; }
                match ctf_formats::mapcodec::decode_map(&fs::read(e.path()).unwrap(), &table) {
                    Ok(t) if t.len() == 20000 => {
                        let stem: String = name[..name.len() - 4].to_ascii_lowercase();
                        fs::write(format!("{out}/{stem}.terrain"), t).unwrap();
                        n += 1;
                    }
                    other => eprintln!("skipped {name}: {}", if other.is_ok() { "unexpected size".to_string() } else { "cannot decode".to_string() }),
                }
            }
            println!("wrote {n} map(s) to {out}; run the server with CTF_MAPS_DIR={out}");
        }
        _ => usage(),
    }
}
