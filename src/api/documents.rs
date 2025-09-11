use std::{fs, path::PathBuf};

use crate::api::attributes::{Goal, Status};
use serde::{Deserialize, Serialize};

use super::attributes::WordCount;

pub trait RenderedDoc {
    fn id(&self) -> usize;
    fn name(&self) -> String;
    fn read(&self) -> Result<String, std::io::Error>;
    // eventually becomes the "term" view
    fn display(&self) -> Result<String, std::io::Error>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Files to be included in the final project, i.e., chapter, section, etc., files
pub struct ProjectFile {
    pub id: usize,
    pub path: PathBuf, // this can be the target of any "rename" operations
    pub description: Option<String>,
    pub current_word_count: Option<WordCount>,
    pub status: Option<Status>,
    pub goal: Option<Goal>,
    // do we want to support document tagging/filtering? probably
    pub tags: Option<Vec<String>>,
}

impl RenderedDoc for ProjectFile {
    fn id(&self) -> usize {
        self.id
    }
    fn name(&self) -> String {
        self.path.display().to_string()
    }

    fn read(&self) -> Result<String, std::io::Error> {
        Ok(fs::read_to_string(&self.path)?)
    }

    fn display(&self) -> Result<String, std::io::Error> {
        Ok(self.read()?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Documents pertaining to the project but not included in the final output; optionally can be
/// associated with a specific ProjectFile
pub struct Note {
    pub id: usize,
    pub path: PathBuf,
    /// Associated document's ID
    pub project_file: Option<usize>,
}

impl RenderedDoc for Note {
    fn id(&self) -> usize {
        self.id
    }
    fn name(&self) -> String {
        self.path.display().to_string()
    }
    fn read(&self) -> Result<String, std::io::Error> {
        Ok(fs::read_to_string(&self.path)?)
    }

    fn display(&self) -> Result<String, std::io::Error> {
        Ok(self.read()?)
    }
}
