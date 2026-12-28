//! Registers Mandara's polkit agent for this session, prints the result and
//! exits (polkitd drops the agent with the connection). Run twice at once to
//! see the "another agent" path:
//! `cargo run -p mandara-services --example polkit_probe`.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod example {

    pub fn main() {
        let agent = mandara_services::polkit::spawn_polkit_agent(true);
        match agent.events.recv_blocking() {
            Ok(event) => println!("{event:?}"),
            Err(_) => println!("agent thread ended"),
        }
        std::thread::sleep(std::time::Duration::from_millis(1500));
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
