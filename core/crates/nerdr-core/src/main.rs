use nerdr_core::cli::{self, USAGE};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match cli::parse(&args) {
        Ok(parsed) => parsed,
        Err(cli::Usage(message)) => {
            eprintln!("nerdr-core: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    cli::run(parsed)
}
