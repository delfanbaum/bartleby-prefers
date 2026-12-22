use clap::Parser;

use bart::cli::{self, Cli};

fn main() {
    let cli = Cli::parse();
    let result = match &cli.command {
        Some(command) => cli::run(&cli, command),
        None => run_bare(&cli),
    };
    if let Err(e) = result {
        eprintln!("bart: {e:#}");
        std::process::exit(1);
    }
}

/// `bart` with no command opens the TUI.
#[cfg(feature = "tui")]
fn run_bare(cli: &Cli) -> anyhow::Result<()> {
    let dir = cli.start_dir()?;
    bart::tui::run(bart::workspace::locate(&dir))
}

/// Without the TUI, `bart` with no command is `bart status`.
#[cfg(not(feature = "tui"))]
fn run_bare(cli: &Cli) -> anyhow::Result<()> {
    cli::run(cli, &cli::Command::Status { json: false })
}
