//! The Prism Codebook command line. Every command goes through the same command layer as the window.
//!
//!   prismcodebook call <command> [json-args] [--project <folder>]
//!       Runs one command and prints its JSON result. With --project, opens that project first.
//!   prismcodebook replay --recipe <recipe.json> --source <file> --out <folder> [--csv <file>]
//!       Replays a recipe on a file. When every step runs, makes a project in <folder> (and writes the canonical CSV);
//!       otherwise prints where it stopped and why, and exits with code 2.
//!   prismcodebook serve [--port 4893]
//!       The development bridge (built with --features dev-server): serves the command layer at
//!       http://127.0.0.1:<port>/rpc so the interface can be tried in a browser. Listens on this computer only.

use prismcodebook_api::Api;
use serde_json::{json, Value};

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn fail(msg: &str) -> ! {
    eprintln!("{}", msg);
    std::process::exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("call") => {
            let cmd = args.get(1).unwrap_or_else(|| fail("usage: prismcodebook call <command> [json-args] [--project <folder>]"));
            let a: Value = match args.get(2).filter(|s| !s.starts_with("--")) {
                Some(s) => serde_json::from_str(s).unwrap_or_else(|e| fail(&format!("the arguments are not valid JSON: {}", e))),
                None => Value::Null,
            };
            let mut api = Api::new();
            if let Some(p) = flag(&args, "--project") {
                api.call("project.open", json!({ "folder": p })).unwrap_or_else(|e| fail(&e.message));
            }
            match api.call(cmd, a) {
                Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap()),
                Err(e) => fail(&e.message),
            }
        }
        Some("replay") => {
            let recipe = flag(&args, "--recipe").unwrap_or_else(|| fail("--recipe is required"));
            let source = flag(&args, "--source").unwrap_or_else(|| fail("--source is required"));
            let out = flag(&args, "--out").unwrap_or_else(|| fail("--out is required"));
            let mut api = Api::new();
            let r = api.call("replay.start", json!({ "path": source, "recipePath": recipe })).unwrap_or_else(|e| fail(&e.message));
            if r["complete"] != true {
                println!("{}", serde_json::to_string_pretty(&r["run"]).unwrap());
                eprintln!("The replay stopped at step {}. Open it in Prism Codebook to map the column, update the step or skip it.", r["stoppedAt"].as_str().unwrap_or("?"));
                std::process::exit(2);
            }
            api.call("replay.accept", json!({ "folder": out })).unwrap_or_else(|e| fail(&e.message));
            if let Some(csv) = flag(&args, "--csv") {
                api.call("export.csv", json!({ "path": csv })).unwrap_or_else(|e| fail(&e.message));
            }
            println!("Every step was reproduced. The project is in {}.", out);
        }
        Some("serve") => {
            #[cfg(feature = "dev-server")]
            {
                let port: u16 = flag(&args, "--port").and_then(|p| p.parse().ok()).unwrap_or(4893);
                serve::run(port);
            }
            #[cfg(not(feature = "dev-server"))]
            fail("this build has no development bridge; build with --features dev-server");
        }
        _ => {
            eprintln!("Prism Codebook {}\n\nusage:\n  prismcodebook call <command> [json-args] [--project <folder>]\n  prismcodebook replay --recipe <recipe.json> --source <file> --out <folder> [--csv <file>]\n  prismcodebook serve [--port 4893]   (development builds)", env!("CARGO_PKG_VERSION"));
            std::process::exit(1);
        }
    }
}

#[cfg(feature = "dev-server")]
mod serve {
    use prismcodebook_api::Api;
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    pub fn run(port: u16) {
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|e| super::fail(&format!("port {} could not be opened: {}", port, e)));
        eprintln!("Prism Codebook development bridge on http://127.0.0.1:{}/rpc", port);
        let mut api = Api::new();
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            if r.read_line(&mut line).is_err() {
                continue;
            }
            let mut len = 0usize;
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
                    break;
                }
                if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = r.read_exact(&mut body);
            let reply = if line.starts_with("POST /rpc") {
                match serde_json::from_slice::<Value>(&body) {
                    Ok(req) => {
                        let cmd = req["cmd"].as_str().unwrap_or("").to_string();
                        match api.call(&cmd, req["args"].clone()) {
                            Ok(v) => json!({ "ok": true, "result": v }),
                            Err(e) => json!({ "ok": false, "error": e }),
                        }
                    }
                    Err(e) => json!({ "ok": false, "error": { "code": "bridge", "message": e.to_string() } }),
                }
            } else {
                json!({ "ok": false, "error": { "code": "bridge", "message": "POST /rpc only" } })
            };
            let b = reply.to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b);
        }
    }
}
