fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => println!("nerdr-core {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("usage: nerdr-core --version");
            std::process::exit(2);
        }
    }
}
