use std::env::current_dir;
use std::fs::{self, OpenOptions};
use std::io::Error;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Error as SerdeError;

use super::attributes::WordCount;
use super::documents::Documents;
use super::project::Project;

// for future reference, i.e., eventually we're doing to need to handle "migrations"...
// const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(thiserror::Error, Debug)]
pub enum DatabaseError {
    #[error(transparent)]
    FileError(#[from] Error),
    #[error(transparent)]
    JsonError(#[from] SerdeError),
    #[error("Tried to get databse information outside a valid bart project directory")]
    NotInProjectError,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct History {
    counts: Vec<WordCount>,
}

pub enum DatabaseValue {
    Project(Project),
    Documents(Documents),
    History(History),
}

pub struct Database {
    project: PathBuf,
    documents: PathBuf,
    history: PathBuf,
}

impl Database {
    /// Creates the .bart directory in the current or provided directory, scaffolds the expected
    /// db files, and returns the path of the database
    pub fn init(target_directory: Option<PathBuf>) -> Result<PathBuf, DatabaseError> {
        let mut bart_directory = current_dir()?;
        if let Some(directory) = target_directory {
            if directory.exists() && directory.is_dir() {
                bart_directory = directory
            }
        }

        // set up directory
        bart_directory.push(".bart/");
        fs::create_dir(&bart_directory)?;

        // touch files
        for file in vec!["project", "documents", "history"] {
            let mut file_path = bart_directory.clone();
            file_path.push(format!("{}.json", file));
            OpenOptions::new()
                .create(true)
                .write(true)
                .open(file_path)?;
        }

        Ok(bart_directory)
    }

    /// Gets the database, assuming that we are inside a project directory; raises an error if not
    /// or if the database is malformed
    pub fn from_env() -> Result<Self, DatabaseError> {
        // project db
        let mut project_file = current_dir()?;
        project_file.push(".bart/project.json");

        // documents_db
        let mut documents_file = current_dir()?;
        documents_file.push(".bart/documents.json");

        // history_Db
        let mut history_file = current_dir()?;
        history_file.push(".bart/history.json");

        if !project_file.exists() || !documents_file.exists() || history_file.exists() {
            return Err(DatabaseError::NotInProjectError);
        }

        Ok(Database {
            project: project_file,
            documents: documents_file,
            history: history_file,
        })
    }

    /// Returns the Project struct from the "database"
    pub fn project(&self) -> Result<Project, DatabaseError> {
        let v: Project = serde_json::from_str(&fs::read_to_string(&self.project)?)?;
        Ok(v)
    }
    /// Returns the Documents struct from the "database"
    pub fn documents(&self) -> Result<Documents, DatabaseError> {
        let v: Documents = serde_json::from_str(&fs::read_to_string(&self.documents)?)?;
        Ok(v)
    }
    /// Returns the History struct from the "database"
    pub fn history(&self) -> Result<History, DatabaseError> {
        let v: History = serde_json::from_str(&fs::read_to_string(&self.history)?)?;
        Ok(v)
    }

    // Saves data (wrapped inside a DatabaseValue) back to the database
    fn save(&self, data: Vec<DatabaseValue>) -> Result<(), DatabaseError> {
        for value in data {
            match value {
                DatabaseValue::Project(project) => {
                    fs::write(&self.project, serde_json::to_string_pretty(&project)?)?
                }
                DatabaseValue::Documents(documents) => {
                    fs::write(&self.documents, serde_json::to_string_pretty(&documents)?)?
                }
                DatabaseValue::History(history) => {
                    fs::write(&self.history, serde_json::to_string_pretty(&history)?)?
                }
            }
        }
        Ok(())
    }
}
