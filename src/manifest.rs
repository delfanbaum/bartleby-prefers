//! The project manifest, `_project.toml`.
//!
//! M1 only reads the manifest. It is parsed with `toml_edit` so that later writes (reorder,
//! exclude, add) can keep comments and layout.

use std::path::Path;

use toml_edit::{DocumentMut, Item, Value};

pub const MANIFEST_NAME: &str = "_project.toml";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manifest {
    /// Project type (`type = "novel"`).
    pub kind: Option<String>,
    /// Source format (`format = "asciidoc"`). Defaults to AsciiDoc.
    pub format: Option<String>,
    /// Project word target.
    pub target: Option<u64>,
    /// Piece filenames, in order, relative to the project root.
    pub pieces: Vec<String>,
    /// Pieces listed in `pieces` that default builds skip.
    pub exclude: Vec<String>,
    pub title: Option<String>,
    pub author: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not valid TOML: {message}")]
    Toml { path: String, message: String },
    #[error("{path}: `{key}` {message}")]
    Field {
        path: String,
        key: String,
        message: String,
    },
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Manifest, ManifestError> {
        let text = std::fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Manifest::parse(&text, &path.display().to_string())
    }

    pub fn parse(text: &str, path: &str) -> Result<Manifest, ManifestError> {
        let doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| {
            ManifestError::Toml {
                path: path.to_string(),
                message: e.message().to_string(),
            }
        })?;
        let field_err = |key: &str, message: &str| ManifestError::Field {
            path: path.to_string(),
            key: key.to_string(),
            message: message.to_string(),
        };

        let get_str = |item: Option<&Item>, key: &str| -> Result<Option<String>, ManifestError> {
            match item {
                None => Ok(None),
                Some(i) => i
                    .as_str()
                    .map(|s| Some(s.to_string()))
                    .ok_or_else(|| field_err(key, "must be a string")),
            }
        };
        let get_list = |key: &str| -> Result<Vec<String>, ManifestError> {
            match doc.get(key) {
                None => Ok(vec![]),
                Some(item) => {
                    let arr = item
                        .as_array()
                        .ok_or_else(|| field_err(key, "must be a list of filenames"))?;
                    arr.iter()
                        .map(|v| match v {
                            Value::String(s) => Ok(s.value().to_string()),
                            _ => Err(field_err(key, "must contain only strings")),
                        })
                        .collect()
                }
            }
        };

        let target = match doc.get("target") {
            None => None,
            Some(item) => match item.as_integer() {
                Some(n) if n >= 0 => Some(n as u64),
                _ => return Err(field_err("target", "must be a non-negative whole number")),
            },
        };

        let front = doc.get("front");
        if let Some(f) = front
            && !f.is_table_like()
        {
            return Err(field_err("front", "must be a table"));
        }
        let front_get = |key: &str| front.and_then(|f| f.as_table_like()).and_then(|t| t.get(key));

        Ok(Manifest {
            kind: get_str(doc.get("type"), "type")?,
            format: get_str(doc.get("format"), "format")?,
            target,
            pieces: get_list("pieces")?,
            exclude: get_list("exclude")?,
            title: get_str(front_get("title"), "front.title")?,
            author: get_str(front_get("author"), "front.author")?,
        })
    }

    pub fn is_excluded(&self, piece: &str) -> bool {
        self.exclude.iter().any(|e| e == piece)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
type = "novel"
target = 90000

pieces = [
  "01-arrival.adoc",
  "02-the-house.adoc",
  "03-cut-dream.adoc",
  "99-acknowledgements.adoc",   # back matter: just a piece
]

exclude = ["03-cut-dream.adoc"]

[front]
title = "The Salt Year"
author = "A. Writer"
toc = true

[front.attributes]
doctype = "book"
"#;

    #[test]
    fn parses_example() {
        let m = Manifest::parse(EXAMPLE, "_project.toml").unwrap();
        assert_eq!(m.kind.as_deref(), Some("novel"));
        assert_eq!(m.target, Some(90000));
        assert_eq!(m.pieces.len(), 4);
        assert!(m.is_excluded("03-cut-dream.adoc"));
        assert!(!m.is_excluded("01-arrival.adoc"));
        assert_eq!(m.title.as_deref(), Some("The Salt Year"));
        assert_eq!(m.author.as_deref(), Some("A. Writer"));
    }

    #[test]
    fn empty_manifest_is_valid() {
        assert_eq!(Manifest::parse("", "x").unwrap(), Manifest::default());
    }

    #[test]
    fn rejects_bad_types() {
        assert!(Manifest::parse("target = \"lots\"", "x").is_err());
        assert!(Manifest::parse("pieces = \"a.adoc\"", "x").is_err());
        assert!(Manifest::parse("pieces = [1]", "x").is_err());
        assert!(Manifest::parse("front = 3", "x").is_err());
        assert!(Manifest::parse("this is not toml", "x").is_err());
    }
}
