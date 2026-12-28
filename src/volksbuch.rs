//! Making a PDF of a build with [`volksbuch`](https://github.com/delfanbaum/volksbuch), which
//! lays out chapbooks. A project's `[volksbuch]` table says how the book looks.
//!
//! `volksbuch` is given HTMLBook on its standard input, with the covers in it.

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use clap::ValueEnum;
use toml_edit::TableLike;

use crate::config::OutputFormat;
use crate::editor;
use crate::manifest::is_inside;
use crate::settings::{self, names, text};

/// What runs `volksbuch` unless the global config says otherwise.
pub const DEFAULT_COMMAND: &str = "volksbuch";

/// The paper to print on. A page is half a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Paper {
    Letter,
    Legal,
    A4,
}

/// Where the covers go when the book is printed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Cover {
    /// With the other pages.
    #[default]
    Inline,
    /// In a PDF of their own, for different paper.
    Separate,
    None,
}

/// The edge of the paper the printer flips on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Flip {
    #[default]
    Long,
    Short,
}

/// The name of a choice, as it's written in a config and passed to `volksbuch`.
pub fn name(choice: impl ValueEnum) -> String {
    let value = choice.to_possible_value();
    value.map(|v| v.get_name().to_string()).unwrap_or_default()
}

/// A side of the cover: its key in the manifest, and the class `volksbuch` knows it by.
const SIDES: [(&str, &str); 4] = [
    ("front_cover", "front-cover"),
    ("inside_front_cover", "inside-front-cover"),
    ("inside_back_cover", "inside-back-cover"),
    ("back_cover", "back-cover"),
];

/// A cover written in HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverFile {
    /// Its key in the manifest.
    pub key: &'static str,
    class: &'static str,
    /// Relative to the project.
    pub file: String,
}

impl CoverFile {
    fn is_front(&self) -> bool {
        matches!(self.class, "front-cover" | "inside-front-cover")
    }
}

/// A project's `[volksbuch]` table. Files are relative to the project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Volksbuch {
    pub css: Vec<String>,
    /// Whether `css` goes over `volksbuch`'s own style. It does unless this is `false`.
    pub default_css: Option<bool>,
    pub paper: Option<Paper>,
    pub cover: Option<Cover>,
    /// Whether to make a front cover if there isn't one. It is unless this is `false`.
    pub make_cover: Option<bool>,
    pub covers: Vec<CoverFile>,
    pub flip: Option<Flip>,
}

/// The global config's `[volksbuch]` table: what depends on the person, not the book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Personal {
    /// What runs `volksbuch`, as typed in a shell. A project can't set it, since that would let
    /// a downloaded project run any command.
    pub command: Option<String>,
    pub flip: Option<Flip>,
}

fn choice<T: ValueEnum>(table: &dyn TableLike, key: &str) -> Result<Option<T>> {
    let Some(value) = text(table, key)? else {
        return Ok(None);
    };
    T::from_str(&value, true).map(Some).map_err(|_| {
        let known: Vec<String> = T::value_variants().iter().cloned().map(name).collect();
        anyhow!("`{key}` is one of {}, not `{value}`", known.join(", "))
    })
}

fn flag(table: &dyn TableLike, key: &str) -> Result<Option<bool>> {
    let read = |item: &toml_edit::Item| item.as_bool();
    match table.get(key) {
        None => Ok(None),
        Some(item) => read(item)
            .map(Some)
            .ok_or_else(|| anyhow!("`{key}` must be true or false")),
    }
}

impl Volksbuch {
    /// Reads the table of a manifest. A key it doesn't know is an error: the only other sign of
    /// a typo would be a book that looks wrong.
    pub fn parse(table: &dyn TableLike) -> Result<Volksbuch> {
        const KEYS: [&str; 6] = ["css", "default_css", "paper", "cover", "make_cover", "flip"];
        for (key, _) in table.iter() {
            if key == "command" {
                bail!("`command` can only be set in your own config, not by a project");
            }
            if !KEYS.contains(&key) && !SIDES.iter().any(|(side, _)| *side == key) {
                bail!("unknown setting `{key}`");
            }
        }
        let inside = |key: &str, file: String| {
            if file.is_empty() || !is_inside(&file) {
                bail!("`{key}` has {file:?}, which isn't a file inside the project");
            }
            Ok(file)
        };
        let css = names(table, "css")?.unwrap_or_default();
        let mut covers = Vec::new();
        for (key, class) in SIDES {
            if let Some(file) = text(table, key)? {
                let file = inside(key, file)?;
                covers.push(CoverFile { key, class, file });
            }
        }
        Ok(Volksbuch {
            css: css
                .into_iter()
                .map(|file| inside("css", file))
                .collect::<Result<_>>()?,
            default_css: flag(table, "default_css")?,
            paper: choice(table, "paper")?,
            cover: choice(table, "cover")?,
            make_cover: flag(table, "make_cover")?,
            covers,
            flip: choice(table, "flip")?,
        })
    }

    /// The files it names.
    pub fn files(&self) -> impl Iterator<Item = &String> {
        self.css.iter().chain(self.covers.iter().map(|c| &c.file))
    }
}

impl Personal {
    /// Reads the table of the global config. Everything else is about a book, so it goes in the
    /// project, where it's the same for everyone.
    pub fn parse(table: &dyn TableLike) -> Result<Personal> {
        for (key, _) in table.iter() {
            if !["command", "flip"].contains(&key) {
                bail!("`{key}` can't be set here, only in a project's own file");
            }
        }
        Ok(Personal {
            command: text(table, "command")?,
            flip: choice(table, "flip")?,
        })
    }
}

/// The flip to use, and where it's from: the command line, the project, the global config.
pub fn flip(asked: Option<Flip>, project: Option<&Volksbuch>) -> Flip {
    asked
        .or(project.and_then(|v| v.flip))
        .or(settings::get().volksbuch.flip)
        .unwrap_or_default()
}

pub fn command() -> &'static str {
    let own = settings::get().volksbuch.command.as_deref();
    own.unwrap_or(DEFAULT_COMMAND)
}

/// Whether `command` can be found. When that's hard to tell, it's taken to be there, and
/// running it will show.
pub fn is_installed(command: &str) -> bool {
    let Some(program) = command.split_whitespace().next() else {
        return false;
    };
    if cfg!(not(unix)) || program.contains(['=', '"', '\'', '\\', '$', '`', '(']) {
        return true;
    }
    // Unquoted, so that a leading `~` works as it will when the command runs.
    std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {program}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub fn not_installed(command: &str) -> String {
    format!(
        "cannot find `{command}`, which makes the PDF. To install volksbuch: \
         `uv tool install git+https://github.com/delfanbaum/volksbuch`. If it's somewhere else, \
         set `command` under [volksbuch] in your own config"
    )
}

/// A PDF to make.
#[derive(Debug)]
pub struct Job<'a> {
    /// The project's folder, as an absolute path.
    pub root: &'a Path,
    pub style: &'a Volksbuch,
    /// `Pdf` or `Print`.
    pub output: OutputFormat,
    pub flip: Flip,
    /// Whether this is the whole book. Part of one is for proofing, and is given no covers.
    pub whole: bool,
    /// Whether the title and front matter are left out, and so the front of the cover.
    pub no_front: bool,
    /// Whether the back matter is left out, and so the back of the cover.
    pub no_back: bool,
}

impl<'a> Job<'a> {
    /// The whole book, with nothing left out.
    pub fn whole(root: &'a Path, style: &'a Volksbuch, output: OutputFormat) -> Job<'a> {
        Job {
            root,
            style,
            output,
            flip: flip(None, Some(style)),
            whole: true,
            no_front: false,
            no_back: false,
        }
    }

    /// Fails if something it needs isn't there, before any work is done.
    pub fn check(&self) -> Result<()> {
        if !is_installed(command()) {
            bail!("{}", not_installed(command()));
        }
        for file in &self.style.css {
            if !self.root.join(file).is_file() {
                bail!("there's no stylesheet {file}, which [volksbuch] names");
            }
        }
        Ok(())
    }

    /// Puts the project's cover files in `html`. Returns it with a warning for each of their
    /// images that is missing.
    pub fn add_covers(&self, html: &str) -> Result<(String, Vec<String>)> {
        let mut covers = String::new();
        let mut warnings = Vec::new();
        if self.whole && self.cover() != Cover::None {
            for cover in &self.style.covers {
                if (cover.is_front() && self.no_front) || (!cover.is_front() && self.no_back) {
                    continue;
                }
                let path = self.root.join(&cover.file);
                let page = std::fs::read_to_string(&path)
                    .with_context(|| format!("cannot read the {} {}", cover.key, cover.file))?;
                let lower = page.to_ascii_lowercase();
                if ["<!doctype", "<html", "<body"]
                    .iter()
                    .any(|t| lower.contains(t))
                {
                    bail!(
                        "{} must hold only what goes on the page, without <html> or <body>",
                        cover.file
                    );
                }
                let folder = path.parent().unwrap_or(self.root);
                let page = locate_images(&page, &cover.file, folder, self.root, &mut warnings);
                covers.push_str(&format!(
                    "<section class=\"{}\">\n{page}\n</section>\n",
                    cover.class
                ));
            }
        }
        let end = html.rfind("</body>").unwrap_or(html.len());
        Ok((
            format!("{}{covers}{}", &html[..end], &html[end..]),
            warnings,
        ))
    }

    /// Makes the PDF called `name` in `folder`, and another for the cover if that's separate.
    /// `volksbuch` says how to print it, and what's wrong with it, on standard error.
    pub fn run(&self, html: &[u8], folder: &Path, name: &str) -> Result<()> {
        let command = command();
        let mut child = editor::shell(command)
            .args(self.arguments(name))
            // So that what it says names the files as they'll be, without this folder.
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .with_context(|| not_installed(command))?;
        if let Some(mut input) = child.stdin.take()
            && let Err(e) = input.write_all(html)
            // It stopped without reading it all, so its exit status says more.
            && e.kind() != ErrorKind::BrokenPipe
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e).context("cannot pass the document to volksbuch");
        }
        let status = child.wait().context("cannot run volksbuch")?;
        finished(status, "volksbuch could not make the PDF")
    }

    /// Starts `volksbuch preview` with `arguments`.
    pub fn preview(&self, arguments: &[OsString]) -> Result<Child> {
        let command = command();
        editor::shell(command)
            .args(arguments)
            .stdin(Stdio::null())
            .spawn()
            .with_context(|| not_installed(command))
    }

    /// The arguments that make `volksbuch` show `document`.
    pub fn preview_arguments(
        &self,
        document: &Path,
        port: Option<u16>,
        no_open: bool,
    ) -> Vec<OsString> {
        let mut args = vec!["preview".into(), document.into()];
        args.extend(self.style_arguments());
        if let Some(port) = port {
            args.extend(["--port".into(), port.to_string().into()]);
        }
        if no_open {
            args.push("--no-open".into());
        }
        args
    }

    fn cover(&self) -> Cover {
        if !self.whole {
            return Cover::Inline;
        }
        match self.style.cover.unwrap_or_default() {
            // Only a book arranged for printing can have its cover apart.
            Cover::Separate if self.output != OutputFormat::Print => Cover::Inline,
            cover => cover,
        }
    }

    /// The arguments that make the PDF `output` from standard input.
    fn arguments(&self, output: &str) -> Vec<OsString> {
        let mut args = vec!["-".into()];
        args.extend(self.style_arguments());
        args.extend(["--cover".into(), name(self.cover()).into()]);
        if self.output == OutputFormat::Print {
            args.extend(["--format".into(), "print".into()]);
            args.extend(["--flip".into(), name(self.flip).into()]);
        }
        args.extend(["--output".into(), output.into()]);
        args
    }

    /// The arguments that say what the document is and how it looks.
    fn style_arguments(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        let mut option = |name: &str, value: PathBuf| {
            args.push(name.into());
            args.push(value.into());
        };
        option("--from", "htmlbook".into());
        option("--base-dir", self.root.into());
        for file in &self.style.css {
            option("--css", self.root.join(file));
        }
        if let Some(paper) = self.style.paper {
            option("--size", name(paper).into());
        }
        if self.style.default_css == Some(false) {
            args.push("--no-default-css".into());
        }
        let make = self.style.make_cover.unwrap_or(true);
        if make && self.whole && !self.no_front && self.cover() != Cover::None {
            args.push("--make-default-cover".into());
        }
        args
    }
}

/// What `volksbuch` stopping with `status` means. `failed` is what to say if it went wrong.
pub fn finished(status: ExitStatus, failed: &str) -> Result<()> {
    match status.code() {
        Some(0) => Ok(()),
        // What a shell says when there's no such program.
        Some(127) => bail!("{}", not_installed(command())),
        _ => bail!("{failed}"),
    }
}

/// What the cover's PDF is called when it's apart from `pages`, as `volksbuch` names it.
pub fn cover_name(pages: &str) -> String {
    format!("{}-cover.pdf", pages.trim_end_matches(".pdf"))
}

/// Where an image that a document names is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Image {
    /// The file, as a URL.
    Found(String),
    Missing,
    /// On the web, or in the document itself.
    Elsewhere,
}

impl Image {
    pub fn url(self) -> Option<String> {
        match self {
            Image::Found(url) => Some(url),
            Image::Missing | Image::Elsewhere => None,
        }
    }
}

/// Finds the image `target`, first beside the file that names it, in `folder`, and then from the
/// project's folder.
pub fn find_image(target: &str, folder: &Path, root: &Path) -> Image {
    if target.contains("://") || target.starts_with("data:") || target.starts_with("file:") {
        return Image::Elsewhere;
    }
    // An absolute path replaces the folder it's joined to.
    [folder, root]
        .into_iter()
        .map(|dir| dir.join(target))
        .find(|path| path.is_file())
        .map_or(Image::Missing, |path| Image::Found(file_url(&path)))
}

/// Returns `html` with the full path of each image in it. One that can't be found is left as it
/// is, with a warning that names `file`, where the HTML is from.
pub fn locate_images(
    html: &str,
    file: &str,
    folder: &Path,
    root: &Path,
    warnings: &mut Vec<String>,
) -> String {
    map_images(html, |src| {
        let found = match find_image(src, folder, root) {
            // It may be written as a URL has to be, such as `a%20b.png`.
            Image::Missing => find_image(&decoded(src), folder, root),
            found => found,
        };
        if found == Image::Missing {
            warnings.push(format!("{file}: there's no image {src}"));
        }
        found.url()
    })
}

/// A path as it was before it was put in a URL and then an attribute.
fn decoded(src: &str) -> String {
    let src = src.replace("&#x27;", "'").replace("&amp;", "&");
    let mut bytes = Vec::new();
    let mut rest = src.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let hex = after.get(..2).filter(|_| byte == b'%');
        let hex = hex.and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(value) => {
                bytes.push(value);
                rest = &after[2..];
            }
            None => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The URL of a file, given its absolute path.
fn file_url(path: &Path) -> String {
    let mut url = "file://".to_string();
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(byte.into());
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// Returns `html` with the `src` of each `<img>` that `replace` gives a new one for changed.
fn map_images(html: &str, mut replace: impl FnMut(&str) -> Option<String>) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut done = 0;
    let mut at = 0;
    while let Some(found) = lower[at..].find("<img") {
        at += found + "<img".len();
        if let Some((start, end)) = source_of(&lower, at) {
            if let Some(new) = replace(&html[start..end]) {
                out.push_str(&html[done..start]);
                out.push_str(&new);
                done = end;
            }
            at = end;
        }
    }
    out + &html[done..]
}

/// Where the quoted value of `src` is in the tag whose attributes start at `at`.
fn source_of(html: &str, mut at: usize) -> Option<(usize, usize)> {
    loop {
        // Up to the next `name="value"`, unless the tag ends first.
        let equals = at + html[at..].find(['=', '>'])?;
        if html[equals..].starts_with('>') {
            return None;
        }
        let name = html[at..equals].split_whitespace().next_back();
        let rest = html[equals + 1..].trim_start();
        let value = html.len() - rest.len();
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' {
            at = value;
            continue;
        }
        let end = value + 1 + rest[1..].find(quote)?;
        if name == Some("src") {
            return Some((value + 1, end));
        }
        at = end + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use toml_edit::DocumentMut;

    fn parse(source: &str) -> Result<Volksbuch> {
        Volksbuch::parse(source.parse::<DocumentMut>().unwrap().as_table())
    }

    fn job(style: &Volksbuch, output: OutputFormat) -> Job<'_> {
        Job {
            root: Path::new("/book"),
            style,
            output,
            flip: Flip::Short,
            whole: true,
            no_front: false,
            no_back: false,
        }
    }

    fn line(job: &Job) -> String {
        let args = job.arguments("x.pdf");
        let args: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
        args.join(" ")
    }

    #[test]
    fn settings_become_options() {
        let style = parse(
            "css = [\"a.css\", \"b.css\"]\ndefault_css = false\npaper = \"a4\"\n\
             cover = \"separate\"\n",
        )
        .unwrap();
        assert_eq!(
            line(&job(&style, OutputFormat::Print)),
            "- --from htmlbook --base-dir /book --css /book/a.css --css /book/b.css --size a4 \
             --no-default-css --make-default-cover --cover separate --format print --flip short \
             --output x.pdf"
        );
        // To read, the cover is with the pages.
        let reading = line(&job(&style, OutputFormat::Pdf));
        assert!(reading.contains("--cover inline"), "{reading}");
        assert!(!reading.contains("--flip"), "{reading}");
        // The preview has no say in the cover's place, so it isn't given one.
        let job = job(&style, OutputFormat::Pdf);
        let preview = job.preview_arguments(Path::new("/x.html"), Some(0), true);
        let preview: Vec<_> = preview.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            preview.join(" "),
            "preview /x.html --from htmlbook --base-dir /book --css /book/a.css \
             --css /book/b.css --size a4 --no-default-css --make-default-cover --port 0 --no-open"
        );
    }

    #[test]
    fn a_cover_is_made_only_where_it_makes_sense() {
        let made = |job: Job| line(&job).contains("--make-default-cover");
        let plain = Volksbuch::default();
        let pdf = |style| job(style, OutputFormat::Pdf);
        assert!(made(pdf(&plain)));
        assert!(!made(Job {
            whole: false,
            ..pdf(&plain)
        }));
        assert!(!made(Job {
            no_front: true,
            ..pdf(&plain)
        }));
        for off in ["cover = \"none\"", "make_cover = false"] {
            let style = parse(off).unwrap();
            assert!(!made(job(&style, OutputFormat::Pdf)), "{off}");
        }
    }

    #[test]
    fn mistakes_in_the_table_are_errors() {
        for (bad, says) in [
            ("makecover = true", "unknown setting `makecover`"),
            ("command = \"rm\"", "only be set in your own config"),
            ("paper = \"a5\"", "letter, legal, a4"),
            ("css = \"a.css\"", "list"),
            ("css = [\"../a.css\"]", "inside the project"),
            ("front_cover = \"/etc/passwd\"", "inside the project"),
            ("make_cover = \"yes\"", "true or false"),
        ] {
            let error = parse(bad).unwrap_err().to_string();
            assert!(error.contains(says), "{bad}: {error}");
        }
    }

    #[test]
    fn only_image_sources_are_changed() {
        let html = "<p title=\"src='a.png'\">é</p><IMG alt=\"a > b\" SRC='a.png'/>\
                    <img alt=\"none\"><img data-src=\"b.png\" src=\"c.png\">";
        let mut seen = Vec::new();
        let out = map_images(html, |src| {
            seen.push(src.to_string());
            (src == "a.png").then(|| "X".to_string())
        });
        assert_eq!(seen, ["a.png", "c.png"]);
        assert_eq!(out, html.replace("SRC='a.png'", "SRC='X'"));
    }

    #[test]
    fn images_are_found_beside_the_file_and_then_from_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("poems")).unwrap();
        for file in ["both.png", "root #1.png", "poems/both.png"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let find = |target| find_image(target, &root.join("poems"), root);
        assert!(matches!(find("both.png"), Image::Found(url) if url.ends_with("/poems/both.png")));
        assert!(
            matches!(find("root #1.png"), Image::Found(url) if url.ends_with("/root%20%231.png"))
        );
        assert_eq!(find("gone.png"), Image::Missing);
        assert_eq!(find("https://example.com/a.png"), Image::Elsewhere);
    }
}
