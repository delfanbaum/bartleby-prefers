use std::{fs, path::PathBuf};

use crate::api::attributes::{Goal, Status};
use serde::{Deserialize, Serialize};

use super::attributes::WordCount;

pub trait Document {
    fn id(&self) -> usize; // but this will change
    fn name(&self) -> String;
    fn read(&self) -> Result<String, std::io::Error>;
    // eventually becomes the "term" view
    fn display(&self) -> Result<String, std::io::Error>;
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Documents {
    working_files: Vec<WorkingFile>,
    notes: Vec<Note>,
    resources: Vec<Resource>,
}

impl Documents {
    /// counts all the counted files and returns
    pub fn next_id(&self) -> usize {
        self.working_files.iter().count()
            + self.notes.iter().count()
            + self.resources.iter().count()
            + 1
    }

    pub fn add_working_file(&mut self, f: WorkingFile) {
        self.working_files.push(f)
    }
    pub fn add_note(&mut self, f: Note) {
        self.notes.push(f)
    }
    pub fn add_resource(&mut self, f: Resource) {
        self.resources.push(f)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkingFile {
    pub id: usize,     // something else
    pub path: PathBuf, // this can be the target of any "rename" operations
    pub description: Option<String>,
    pub current_word_count: Option<WordCount>,
    pub status: Option<Status>,
    pub goal: Option<Goal>,
    // do we want to support document tagging/filtering? probably
    pub tags: Option<Vec<String>>,
}

impl Document for WorkingFile {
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

#[derive(Debug, Serialize, Deserialize)]
pub struct Note {
    pub id: usize,
    pub path: PathBuf,
    /// Associated document's ID
    pub document: Option<usize>,
}

impl Document for Note {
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

#[derive(Debug, Serialize, Deserialize)]
pub struct Resource {
    pub id: usize,
    pub path: PathBuf,
}

impl Document for Resource {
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
