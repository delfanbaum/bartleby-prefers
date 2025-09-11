use bart::api::builder::{build, Builder};
use bart::api::database::Database;
use clap::Parser;

fn main() {
    let args = Builder::parse();
    let db = match Database::from_env() {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Error running bart: {}", e);
            std::process::exit(1)
        }
    };
    let project = match db.project() {
        Ok(project) => project,
        Err(e) => {
            eprintln!("Error running bart: {}", e);
            std::process::exit(1)
        }
    };

    if let Err(e) = build(args, project) {
        eprintln!("Error running bart: {}", e);
        std::process::exit(1)
    }
}
