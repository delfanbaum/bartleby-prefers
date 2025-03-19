use crate::{document::Document, markup::SupportedMarkup};
use serde::{Deserialize, Serialize};
use std::{
    env::current_dir,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tabled::{builder::Builder, settings::Style as TabledStyle};

#[derive(Debug, Serialize, Deserialize)]
pub struct BartProject {
    root: PathBuf,
    pub name: String,
    pub byline: Option<String>,
    pub markup_language: SupportedMarkup,
    pub break_between_documents: bool,
    pub documents: Vec<Document>,
    pub word_count: usize,
    //pub last_updated:  look at time crate
}

impl Default for BartProject {
    fn default() -> Self {
        BartProject {
            root: current_dir().unwrap(),
            name: "A New Project".to_string(),
            byline: None,
            markup_language: SupportedMarkup::Asciidoc,
            break_between_documents: false,
            documents: vec![],
            word_count: 0,
        }
    }
}

impl BartProject {
    pub fn init(name: Option<String>, byline: Option<String>, directory: Option<String>) {
        let project_dir = match directory {
            Some(dir) => {
                let mut current = current_dir().unwrap();
                current.push(Path::new(&dir));
                fs::create_dir(&current).expect("Unable to create directory {current}");
                current
            }
            None => current_dir().unwrap(),
        };
        let project = BartProject {
            root: project_dir.clone(),
            name: name.unwrap_or(format!("{}", project_dir.display())),
            byline,
            ..Default::default()
        };

        project.save();
    }

    pub fn read_in_project() -> BartProject {
        let toml_file = get_project_toml();
        let toml = fs::read_to_string(toml_file).expect("Unable to read in project configuration");
        let project: BartProject = toml::from_str(&toml).unwrap();
        for doc in project.documents.iter() {
            if !doc.path.is_file() {
                eprintln!(
                    "{} appears to be missing. Please fix the path in .bart.toml",
                    doc.file_name()
                )
            }
        }
        project
    }

    /// Creates a project from a single file, usually for the purposes of building a file (where we
    /// may not always need/want to have a project associated, e.g., a short story in a single
    /// markdown file).
    ///
    /// TODO: pull in any config from the project TOML if present, e.g., custom styling
    pub fn from_file(file: String) -> BartProject {
        let fp: PathBuf = [file].iter().collect();
        assert!(fp.is_file());
        BartProject {
            name: fp.file_name().unwrap().to_str().unwrap().to_string(),
            documents: vec![Document {
                path: fp,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    pub fn add_document(&mut self, doc: Document, position: Option<usize>) {
        if !doc.path.is_file() {
            let mut f = fs::File::create(&doc.path).expect("Unable to create {doc}.");
            f.write_all("".as_bytes())
                .expect("Unable to write to {doc}.");
        }
        if let Some(position) = position {
            self.documents.insert(position, doc)
        } else {
            self.documents.push(doc);
        }
        self.save()
    }

    pub fn move_document(&mut self, doc_pos: usize, new_pos: usize) {
        let doc = self.documents.remove(doc_pos);
        // if it's the last, put it last without worrying about the index
        if new_pos > self.documents.len() {
            self.documents.push(doc);
        } else {
            self.documents.insert(new_pos, doc);
        }
        self.save()
    }

    fn save(&self) {
        let project_toml = toml::to_string(&self).unwrap();
        let toml_file = get_project_toml();
        if !toml_file.is_file() {
            println!("Creating project manifest...")
        }
        fs::write(toml_file, project_toml).expect("Unable to write project manifest.");
    }

    pub fn print_list(self) -> String {
        let mut builder = Builder::new();
        builder.push_record(["Pos.".to_string(), "Document".to_string()]);
        for (pos, doc) in self.documents.iter().enumerate() {
            builder.push_record([pos.to_string(), doc.file_name()])
        }
        println!(); // blank line for beauty reasons
        builder.build().with(TabledStyle::psql()).to_string()
    }
}

// Assumes you're in the project directory
fn get_project_toml() -> PathBuf {
    let mut project_toml = current_dir().unwrap();
    project_toml.push(".bart");
    project_toml.set_extension("toml");
    project_toml
}
