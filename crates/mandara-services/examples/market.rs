//! Dev tool: lists marketplace plugins. `cargo run -p mandara-services --example market [query]`
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod example {
    pub fn main() {
        let q = std::env::args().nth(1).unwrap_or_default();
        match mandara_services::marketplace::search(&q) {
            Ok(found) => {
                println!("{} of {} plugin(s) for {:?}", found.items.len(), found.total, q);
                for l in found.items.iter().take(5) {
                    println!("  {} ({} stars) — {}", l.full_name, l.stargazers_count, l.description.clone().unwrap_or_default());
                }
            }
            Err(e) => eprintln!("error: {e}"),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn main() {
    example::main()
}

#[cfg(windows)]
fn main() {
    eprintln!("a dev tool of the Linux and FreeBSD service stack: it has nothing to show here");
    std::process::exit(2);
}
