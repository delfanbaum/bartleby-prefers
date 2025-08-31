use core::panic;
use std::{fs, path::PathBuf};

use crate::goals::{Goal, Status};
use crate::{build, markup::SupportedMarkup};
use serde::{Deserialize, Serialize};

/// Generic document container
pub trait Document {
    /// Utility function to get the name of either the document or file
    fn name(&self) -> String;

    /// Reads the file to a string for further processing
    fn read(&self) -> String;
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkingFile {
    pub id: usize,
    pub path: PathBuf,
    pub word_count: usize,
    pub status: Option<Status>,
    pub tags: Option<Vec<String>>,
    pub goal: Option<Goal>,
}

impl Document for WorkingFile {
    fn name(&self) -> String {
        self.path.display().to_string()
    }

    fn read(&self) -> String {
        fs::read_to_string(&self.path).expect("Error reading file {self.path}")
    }
}
