use std::env::current_dir;
use std::fs::{self, OpenOptions};
use std::io::Error;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{from_str, Error as SerdeError};

use super::attributes::WordCount;
use super::documents::Documents;
use super::project::Project;

const DB_VERSION: f64 = 1.0;

#[derive(thiserror::Error, Debug)]
pub enum DatabaseError {
    #[error(transparent)]
    FileError(#[from] Error),
    #[error(transparent)]
    JsonError(#[from] SerdeError),
    #[error("Tried to get databse information outside a valid bart project directory")]
    NotInProjectError,
    #[error("Invalid database version")]
    InvalidVersion,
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
    _version: f64, // placeholder for if/when we need to do a "migration"
    project_db: PathBuf,
    documents_db: PathBuf,
    history_db: PathBuf,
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
        // set db version
        let mut version_file = bart_directory.clone();
        version_file.push(".bart-version");
        fs::write(version_file, &format!("{}", DB_VERSION))?;

        Ok(bart_directory)
    }

    /// Gets the database, assuming that we are inside a project directory; raises an error if not
    /// or if the database is malformed
    pub fn from_env() -> Result<Self, DatabaseError> {
        let version_file = PathBuf::from(".bart/.bart-version");
        let project_file = PathBuf::from(".bart/project.json");
        let documents_file = PathBuf::from(".bart/documents.json");
        let history_file = PathBuf::from(".bart/history.json");

        if !project_file.exists()
            || !documents_file.exists()
            || !history_file.exists()
            || !version_file.exists()
        {
            return Err(DatabaseError::NotInProjectError);
        }

        let db_version_string = fs::read_to_string(version_file)?;
        let db_version: f64 = match from_str(db_version_string.trim()) {
            Ok(value) => value,
            Err(_) => return Err(DatabaseError::InvalidVersion),
        };

        if db_version != DB_VERSION {
            return Err(DatabaseError::InvalidVersion);
        }

        Ok(Database {
            _version: db_version,
            project_db: project_file,
            documents_db: documents_file,
            history_db: history_file,
        })
    }

    /// Returns the Project struct from the "database"
    pub fn project(&self) -> Result<Project, DatabaseError> {
        let v: Project = serde_json::from_str(&fs::read_to_string(&self.project_db)?)?;
        Ok(v)
    }
    /// Returns the Documents struct from the "database"
    pub fn documents(&self) -> Result<Documents, DatabaseError> {
        let v: Documents = serde_json::from_str(&fs::read_to_string(&self.documents_db)?)?;
        Ok(v)
    }
    /// Returns the History struct from the "database"
    pub fn history(&self) -> Result<History, DatabaseError> {
        let v: History = serde_json::from_str(&fs::read_to_string(&self.history_db)?)?;
        Ok(v)
    }

    // Saves data (wrapped inside a DatabaseValue) back to the database
    fn save(&self, data: Vec<DatabaseValue>) -> Result<(), DatabaseError> {
        for value in data {
            match value {
                DatabaseValue::Project(project) => {
                    fs::write(&self.project_db, serde_json::to_string_pretty(&project)?)?
                }
                DatabaseValue::Documents(documents) => {
                    fs::write(&self.documents_db, serde_json::to_string_pretty(&documents)?)?
                }
                DatabaseValue::History(history) => {
                    fs::write(&self.history_db, serde_json::to_string_pretty(&history)?)?
                }
            }
        }
        Ok(())
    }
}
