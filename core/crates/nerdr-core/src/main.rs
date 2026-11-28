fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => println!("nerdr-core {}", env!("CARGO_PKG_VERSION")),
        Some("server") => {
            if let Err(e) = nerdr_core::server::run() {
                eprintln!("nerdr-core: {e}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("usage: nerdr-core server | --version");
            std::process::exit(2);
        }
    }
}
