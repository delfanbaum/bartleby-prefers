use crate::{document::Document, goals::Goal, markup::SupportedMarkup};
use serde::{Deserialize, Serialize};
use std::{
    env::current_dir,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize)]
/// 
pub struct Project {
    root: PathBuf, // can get rid of this
    pub name: String,
    pub byline: Option<String>,
    pub markup_language: SupportedMarkup,
    pub break_between_documents: bool,
    pub word_count: usize,
    pub goal: Option<Goal>, //pub last_updated:  look at time crate
}

impl Project {
    pub fn init(name: Option<String>, byline: Option<String>, directory: Option<String>) {
        // the directory is only used to create it, and then save the data file the first time;
        // otherwise it should always assume you're in the working directory
        let project_dir = match directory {
            Some(dir) => {
                let mut current = current_dir().unwrap();
                current.push(Path::new(&dir));
                fs::create_dir(&current).expect("Unable to create directory {current}");
                current
            }
            None => current_dir().unwrap(),
        };
        let project = Project {
            root: project_dir.clone(),
            name: name.unwrap_or(format!("{}", project_dir.display())),
            byline,
            ..Default::default()
        };

        project.sync();
    }

    pub fn read_in_project() -> Project {
        let toml_file = get_project_toml();
        let toml = fs::read_to_string(toml_file).expect("Unable to read in project configuration");
        let project: Project = toml::from_str(&toml).unwrap();
        for doc in project.documents.iter() {
            if !doc.path.is_file() {
                eprintln!(
                    "{} appears to be missing. Please fix the path in .bart.toml",
                    doc.file_name()
                )
            }
        }
        project
    }
}

// Assumes you're in the project directory
fn get_project_toml() -> PathBuf {
    let mut project_toml = current_dir().unwrap();
    project_toml.push(".bart");
    project_toml.set_extension("toml");
    project_toml
}
