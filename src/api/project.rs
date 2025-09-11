use std::fs::OpenOptions;

use serde::{Deserialize, Serialize};

use super::attributes::{Goal, WordCount};
use super::documents::{Note, ProjectFile};
use super::errors::ProjectError;
use super::markup::SupportedMarkup;

#[derive(Debug, Serialize, Deserialize)]
/// Struct containing project information, as well as project-specific options
pub struct Project {
    // info for builds, display, etc.
    pub name: String,
    pub title: Option<String>,
    pub byline: Option<String>,

    // project files and notes
    pub files: Vec<ProjectFile>,
    pub notes: Vec<Note>,

    // project options
    pub markup_language: SupportedMarkup,
    pub word_counts_per_file: bool,
    pub page_break_between_documents: bool,
    pub thematic_break_between_documents: bool,

    // word counts and goals
    pub current_word_count: Option<WordCount>,
    pub goal: Option<Goal>, //pub last_updated:  look at time crate
}

impl Project {
    pub fn new(name: String, title: Option<String>, byline: Option<String>) -> Self {
        Self {
            name,
            title,
            byline,
            markup_language: SupportedMarkup::Asciidoc,
            word_counts_per_file: false,
            page_break_between_documents: false,
            thematic_break_between_documents: false,
            files: vec![],
            notes: vec![],
            current_word_count: None,
            goal: None,
        }
    }

    //
    // Project file functions
    //
    pub fn get_file_by_id(&self, id: usize) -> Option<&ProjectFile> {
        self.files.iter().find(|f| f.id == id)
    }

    pub fn add_document(
        &mut self,
        doc: ProjectFile,
        position: Option<usize>,
    ) -> Result<(), ProjectError> {
        if !doc.path.is_file() {
            OpenOptions::new()
                .create(true)
                .write(true)
                .open(&doc.path)?;
        }
        if let Some(position) = position {
            self.files.insert(position, doc)
        } else {
            self.files.push(doc);
        }
        Ok(())
    }

    pub fn move_document(&mut self, doc_pos: usize, new_pos: usize) {
        let doc = self.files.remove(doc_pos);
        // if it's the last, put it last without worrying about the index
        if new_pos > self.files.len() {
            self.files.push(doc);
        } else {
            self.files.insert(new_pos, doc);
        }
    }

    //
    // Notes functions
    //
    pub fn get_note_by_id(&self, id: usize) -> Option<&Note> {
        self.notes.iter().find(|f| f.id == id)
    }

    //
    // Project utility functions
    //

    /// counts all the counted files and returns the next id
    fn next_id(&self) -> usize {
        self.files.iter().count() + self.notes.iter().count() + 1
    }
}
