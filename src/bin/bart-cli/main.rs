use bart::cli::args::Cli;
use bart::cli::run::run_bart;
use clap::Parser;

fn main() {
    let args = Cli::parse();

    if let Err(e) = run_bart(args) {
        eprintln!("Error running bart: {}", e);
        std::process::exit(1)
    }
}
