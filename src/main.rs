use clap::Parser;

use bart::cli::{self, Cli};
use bart::workspace;

fn main() {
    let cli = Cli::parse();
    let result = match &cli.command {
        Some(command) => cli::run(&cli, command),
        None => cli
            .start_dir()
            .and_then(|dir| bart::tui::run(workspace::locate(&dir))),
    };
    if let Err(e) = result {
        eprintln!("bart: {e:#}");
        std::process::exit(1);
    }
}
