//! Build settings, layered.
//!
//! Every layer (command line, project manifest, and later a global config file) is read into a
//! [`BuildConfig`], where each field is optional. [`BuildConfig::merge`] fills what one layer
//! leaves unset from the next, and [`BuildConfig::resolve`] fills what's still unset with the
//! built-in defaults. Adding a layer means parsing it into a `BuildConfig` and merging it in the
//! right place. Nothing else changes.

use std::path::PathBuf;

/// An output a build can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputFormat {
    Html,
    /// HTML marked up as a book, for tools that lay out pages.
    Htmlbook,
    Docx,
    /// A chapbook to read on a screen, made by `volksbuch`.
    Pdf,
    /// The same, arranged to print two-sided, fold and staple.
    Print,
}

impl OutputFormat {
    pub const ALL: [OutputFormat; 5] = [
        OutputFormat::Html,
        OutputFormat::Htmlbook,
        OutputFormat::Docx,
        OutputFormat::Pdf,
        OutputFormat::Print,
    ];

    pub fn name(self) -> &'static str {
        match self {
            OutputFormat::Html => "html",
            OutputFormat::Htmlbook => "htmlbook",
            OutputFormat::Docx => "docx",
            OutputFormat::Pdf => "pdf",
            OutputFormat::Print => "print",
        }
    }

    /// What a build called `stem` is written to. Each format has its own, so that building one
    /// never replaces another.
    pub fn file_name(self, stem: &str) -> String {
        match self {
            OutputFormat::Htmlbook => format!("{stem}.htmlbook.html"),
            OutputFormat::Print => format!("{stem}-print.pdf"),
            OutputFormat::Html | OutputFormat::Docx | OutputFormat::Pdf => {
                format!("{stem}.{}", self.name())
            }
        }
    }

    /// Whether `volksbuch` makes it, from HTMLBook.
    pub fn is_pdf(self) -> bool {
        matches!(self, OutputFormat::Pdf | OutputFormat::Print)
    }

    pub fn parse(text: &str) -> Result<OutputFormat, String> {
        let wanted = text.trim().to_ascii_lowercase();
        OutputFormat::ALL
            .into_iter()
            .find(|f| f.name() == wanted)
            .ok_or_else(|| {
                let known: Vec<_> = OutputFormat::ALL.iter().map(|f| f.name()).collect();
                format!(
                    "unknown output format `{}` (expected one of: {})",
                    text.trim(),
                    known.join(", ")
                )
            })
    }
}

/// One layer of build settings. A field of `None` means the layer doesn't say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildConfig {
    pub format: Option<OutputFormat>,
    /// The output folder. A relative path is relative to the project root.
    pub output: Option<PathBuf>,
    /// Whether to list the open to-dos after a build.
    pub todos: Option<bool>,
}

/// Build settings with every field decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBuild {
    pub format: OutputFormat,
    pub output: PathBuf,
    pub todos: bool,
}

pub const DEFAULT_FORMAT: OutputFormat = OutputFormat::Html;
pub const DEFAULT_OUTPUT: &str = "build";

impl BuildConfig {
    /// Keeps this layer's settings and takes whatever it leaves unset from `lower`.
    pub fn merge(self, lower: BuildConfig) -> BuildConfig {
        BuildConfig {
            format: self.format.or(lower.format),
            output: self.output.or(lower.output),
            todos: self.todos.or(lower.todos),
        }
    }

    /// Fills what is still unset with the built-in defaults.
    pub fn resolve(self) -> ResolvedBuild {
        ResolvedBuild {
            format: self.format.unwrap_or(DEFAULT_FORMAT),
            output: self.output.unwrap_or_else(|| PathBuf::from(DEFAULT_OUTPUT)),
            todos: self.todos.unwrap_or(false),
        }
    }
}

/// The settings for a build: the command line over the project over the global config. There is
/// no global config yet, so callers pass `BuildConfig::default()` for it.
pub fn resolve(cli: BuildConfig, project: BuildConfig, global: BuildConfig) -> ResolvedBuild {
    cli.merge(project).merge(global).resolve()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(format: Option<OutputFormat>, output: Option<&str>) -> BuildConfig {
        BuildConfig {
            format,
            output: output.map(PathBuf::from),
            todos: None,
        }
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        let r = resolve(Default::default(), Default::default(), Default::default());
        assert_eq!(r.format, OutputFormat::Html);
        assert_eq!(r.output, PathBuf::from("build"));
    }

    #[test]
    fn higher_layers_win_field_by_field() {
        let cli = layer(Some(OutputFormat::Docx), None);
        let project = layer(Some(OutputFormat::Html), Some("out"));
        let global = layer(None, Some("elsewhere"));
        let r = resolve(cli, project, global);
        assert_eq!(r.format, OutputFormat::Docx);
        assert_eq!(r.output, PathBuf::from("out"));
    }

    #[test]
    fn global_fills_what_project_leaves_unset() {
        let global = layer(Some(OutputFormat::Docx), Some("g"));
        let r = resolve(Default::default(), layer(None, Some("p")), global);
        assert_eq!(r.format, OutputFormat::Docx);
        assert_eq!(r.output, PathBuf::from("p"));
    }

    #[test]
    fn parses_formats() {
        assert_eq!(OutputFormat::parse(" DOCX "), Ok(OutputFormat::Docx));
        assert!(
            OutputFormat::parse("epub")
                .unwrap_err()
                .contains("html, htmlbook, docx, pdf, print")
        );
    }
}
