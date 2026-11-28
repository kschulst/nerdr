use nerdr_core::cli::{self, Cmd, USAGE};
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
    match parsed.cmd {
        Cmd::Version => {
            println!("nerdr-core {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Cmd::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Cmd::Server => match nerdr_core::server::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("nerdr-core: {e}");
                ExitCode::from(1)
            }
        },
        _ => cli::run(parsed),
    }
}
