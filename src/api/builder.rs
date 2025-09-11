use core::fmt;
use std::fmt::Display;

use clap::{Parser, ValueEnum};

use super::errors::BuildError;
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

#[derive(Parser)]
#[command(version, about, long_about = None)]
pub struct Builder {
    /// Desired output format
    target: BuildTargets,
    /// Whether or not to include any note files in the build (Note: notes associated with
    /// documents will be printed after the document they're associated with)
    include_notes: bool,
}

pub fn build(_args: Builder, _project: Project) -> Result<(), BuildError> {
    todo!()
}
