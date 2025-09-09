use core::fmt;
use std::fmt::Display;

use clap::ValueEnum;

use super::documents::Documents;
use super::project::Project;

#[derive(Debug, ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum BuildTargets {
    Html,
    Word,
}

impl Display for BuildTargets {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BuildTargets::Html => write!(f, "html"),
            BuildTargets::Word => write!(f, "word"),
        }
    }
}

/// struct used to build the files, eventually
pub struct Builder {
    project: Project,
    documents: Documents,
    target: BuildTargets,
    /// Whether or not to print notes after the files they're about
    notes_with_files: bool,
}
