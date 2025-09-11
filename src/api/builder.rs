use core::fmt;
use std::env::current_dir;
use std::fmt::Display;
use std::fs;
use std::path::PathBuf;

use asciidocr::backends::docx::render_docx;
use asciidocr::backends::htmls::render_htmlbook;
use asciidocr::parser::Parser as AdocParser;
use asciidocr::scanner::Scanner;
use clap::{ArgAction, Parser, ValueEnum};

use crate::api::markup::SupportedMarkup;

use super::documents::RenderedDoc;
use super::errors::BuildError;
use super::project::Project;

#[derive(Debug, ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum BuildTargets {
    Html,
    Word,
}

impl BuildTargets {
    fn extension(&self) -> &str {
        match self {
            BuildTargets::Html => "html",
            BuildTargets::Word => "docx",
        }
    }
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

    #[arg(short, long)]
    output_name: Option<String>,

    /// Whether or not to include any note files in the build (Note: notes associated with
    /// documents will be printed after the document they're associated with)
    #[arg(short, long, action=ArgAction::SetFalse)]
    include_notes: bool,
}

pub fn build(args: Builder, project: Project) -> Result<(), BuildError> {
    let mut combined = String::new();

    for file in project.files {
        combined.push_str(&file.read()?);
    }

    let output_path = match args.output_name {
        Some(name) => PathBuf::from(name),
        None => PathBuf::from(format!("{}.{}", project.name, args.target.extension())),
    };

    match project.markup_language {
        SupportedMarkup::Asciidoc => build_asciidoc(combined, args.target, output_path),
        _ => todo!(),
    }
}

fn build_asciidoc(
    combined: String,
    target: BuildTargets,
    output_path: PathBuf,
) -> Result<(), BuildError> {
    let graph = AdocParser::new(current_dir()?).parse(Scanner::new(&combined))?;
    Ok(match target {
        BuildTargets::Html => fs::write(&output_path, render_htmlbook(&graph)?)?,
        BuildTargets::Word => render_docx(&graph, &output_path)?,
    })
}
