use super::args::{Cli, Commands};
use crate::{build::Builder, document::Document, project::BartProject};
use clap::Parser;
use std::fs;
use tabled::{builder::Builder, settings::Style as TabledStyle};

pub fn parse() {
    let args = Cli::parse();
    match args.command {
        Commands::Init {
            name,
            byline,
            directory,
        } => BartProject::init(name, byline, directory),
        Commands::Add { file, position } => {
            let mut project = BartProject::read_in_project();
            let doc = Document {
                path: [file].iter().collect(),
                ..Default::default()
            };
            project.add_document(doc, position)
        }
        Commands::Build { format, file } => {
            todo!()
        }
        Commands::Ls => {
            let project = BartProject::read_in_project();
            let mut builder = Builder::new();
            builder.push_record(["Pos.".to_string(), "Document".to_string()]);
            for (pos, doc) in project.documents.iter().enumerate() {
                builder.push_record([pos.to_string(), doc.file_name()])
            }
            println!(); // blank line for beauty reasons
            builder.build().with(TabledStyle::psql()).to_string()
        }
        Commands::Move {
            document_position,
            new_position,
        } => {
            let mut project = BartProject::read_in_project();
            project.move_document(document_position, new_position)
        }
        Commands::Remove { file, delete } => {
            let mut project = BartProject::read_in_project();
            project.documents.retain(|doc| doc.file_name() != file);
            if delete {
                fs::remove_file(file).expect("Unable to delete file");
            }
        }
        Commands::Counts { file: _ } => todo!(),
    }
}
