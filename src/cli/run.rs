use std::env::current_dir;

use crate::api::database::{Database, DatabaseValue};
use crate::api::project::Project;

use super::args::{Cli, Commands};
use anyhow::Result;

pub fn run_bart(args: Cli) -> Result<()> {
    match args.command {
        Commands::Init {
            name,
            title,
            byline,
            directory,
        } => {
            let mut target_directory = current_dir()?;
            if &directory != "." {
                target_directory.push(&directory);
            }
            let db = Database::init(target_directory)?;
            let project_name = match name {
                Some(name) => name,
                None => {
                    if &directory != "." {
                        directory
                    } else {
                        "New Project".to_string()
                    }
                }
            };
            let project = Project::new(project_name, title, byline);

            Ok(db.save(vec![DatabaseValue::Project(project)])?)
        }
        _ => todo!(),
    }
}
