use clap::Parser;

use bart::cli::{self, Cli};
use bart::{settings, warn_line};

fn main() {
    #[cfg(all(feature = "completions", not(target_family = "wasm")))]
    bart::complete::run();
    let cli = Cli::parse();
    match settings::load() {
        Ok(mut settings) => {
            if let Some(name) = &cli.manifest {
                match settings::check_manifests(vec![name.clone()]) {
                    Ok(names) => settings.manifests = Some(names),
                    Err(e) => {
                        warn_line!("bart: {e:#}");
                        std::process::exit(1);
                    }
                }
            }
            for warning in &settings.warnings {
                warn_line!("warning: {warning}");
            }
            settings::install(settings);
        }
        Err(e) => {
            warn_line!("bart: {e:#}");
            std::process::exit(1);
        }
    }
    let result = match &cli.command {
        Some(command) => cli::run(&cli, command),
        None => run_bare(&cli),
    };
    if let Err(e) = result {
        warn_line!("bart: {e:#}");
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
    cli::run(
        cli,
        &cli::Command::Status {
            json: false,
            with_dead_letters: false,
        },
    )
}
