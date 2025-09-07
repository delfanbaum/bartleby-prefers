use core::panic;
use std::{fs, path::PathBuf};

use crate::api::attributes::{Goal, Status};
use crate::{build, markup::SupportedMarkup};
use serde::{Deserialize, Serialize};

use super::attributes::WordCount;

pub trait Document {
    fn id() -> usize {} // but this will change
    fn name() -> String {}
    fn read() -> String {}
    // eventually becomes the "term" view
    fn display() -> String {}
}

pub struct Documents {
    working_files: Vec<WorkingFile>,
    notes: Vec<Note>,
    resources: Vec<Resource>,
}

pub struct WorkingFile {
    pub id: usize,     // something else
    pub path: PathBuf, // this can be the target of any "rename" operations
    pub word_count: Vec<WordCount>,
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

    fn read(&self) -> String {
        fs::read_to_string(&self.path).expect("Error reading file {self.path}")
    }

    fn display() -> String {
        self.read()
    }
}

pub struct Note {}
pub struct Resource {} // what kinds of resources do we allow?
