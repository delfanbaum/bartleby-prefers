use serde::{Deserialize, Serialize};

use super::attributes::{Goal, WordCount};
use super::markup::SupportedMarkup;

#[derive(Debug, Serialize, Deserialize)]
/// Struct containing project information, as well as project-specific options
pub struct Project {
    // info for builds, display, etc.
    pub name: String,
    pub title: Option<String>,
    pub byline: Option<String>,
    pub markup_language: SupportedMarkup,

    // project-specific options
    pub word_counts_per_file: bool,
    pub page_break_between_documents: bool,
    pub thematic_break_between_documents: bool,

    // word counts and goals
    pub current_word_count: Option<WordCount>,
    pub goal: Option<Goal>, //pub last_updated:  look at time crate
}
