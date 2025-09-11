use serde_json::Error as SerdeError;
use std::io::Error;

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

#[derive(thiserror::Error, Debug)]
pub enum ProjectError {
    #[error(transparent)]
    FileError(#[from] Error),
}

#[derive(thiserror::Error, Debug)]
pub enum BuildError {
    #[error(transparent)]
    FileError(#[from] Error),
}
