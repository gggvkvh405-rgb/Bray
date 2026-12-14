//! ByAzen diagnostic CLI (`byazen.exe`).
//!
//! Exercises the ported security/policy logic from the command line:
//! SSRF guard for backend fetches, download filename sanitisation, log
//! redaction, search-engine routing. Exit codes: 0 = ok, 1 = usage/error,
//! 2 = policy deny.

use std::process::exit;

fn usage() -> ! {
    eprintln!("usage:");
    eprintln!("  byazen ssrf <url>                    check backend fetch policy (SSRF guard)");
    eprintln!("  byazen sanitize <name>               sanitise a download filename");
    eprintln!("  byazen redact <url>                  redact secrets in a URL for logging");
    eprintln!("  byazen search <engine> <query...>    build a search URL (e.g. duck, yandex)");
    eprintln!("  byazen version");
    exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("version") | Some("--version") | Some("-V") => {
            println!("byazen {}", env!("CARGO_PKG_VERSION"));
        }

        Some("ssrf") => {
            let url = args.get(2).unwrap_or_else(|| usage());
            match byazen_network::check_proxy_target(url) {
                Ok(()) => println!("ALLOW  {url}"),
                Err(e) => {
                    println!("DENY   [{code}] {msg}", code = e.code(), msg = e.safe_message());
                    exit(2);
                }
            }
        }

        Some("sanitize") => {
            let name = args.get(2).unwrap_or_else(|| usage());
            println!("{}", byazen_downloads::sanitize_filename(name));
        }

        Some("redact") => {
            let url = args.get(2).unwrap_or_else(|| usage());
            println!("{}", byazen_core::url::redact_url_for_log(url));
        }

        Some("search") => {
            if args.len() < 4 {
                usage();
            }
            let engine = match byazen_core::search::SearchEngine::from_key(&args[2]) {
                Some(e) => e,
                None => {
                    eprintln!("unknown engine: {}", args[2]);
                    exit(1);
                }
            };
            let query = args[3..].join(" ");
            println!("{}", engine.search_url(&query));
        }

        _ => usage(),
    }
}
