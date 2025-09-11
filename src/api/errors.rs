use anyhow::Error as AnyhowError;
use asciidocr::backends::ConversionError;
use asciidocr::parser::ParserError;
use serde_json::Error as SerdeError;
use std::io::Error;

#[derive(thiserror::Error, Debug)]
pub enum ApiError {
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error(transparent)]
    Build(#[from] BuildError),
}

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
    #[error(transparent)]
    AsciidocParseError(#[from] ParserError),
    #[error(transparent)]
    AsciidocConversionError(#[from] ConversionError),
    // This one will go away with asciidocr 0.1.11
    #[error(transparent)]
    AnyhowError(#[from] AnyhowError),
}
