//! Finding the images of the pieces in a build, each from its own piece's folder.

use std::path::Path;

use asciidocr::graph::blocks::{Block, BlockMacroName};
use asciidocr::graph::inlines::{Inline, InlineRefVariant};
use asciidocr::graph::location::Location;

use crate::volksbuch::{Image, find_file, find_image};

/// How an image's full path is to be written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum As {
    /// As HTML takes it.
    Url,
    /// As DOCX reads it.
    Path,
}

/// Gives each image in `blocks` its full path. An image that isn't in its piece's folder or in
/// `root` is left as it is, with a warning.
pub(super) fn locate(blocks: &mut [Block], root: &Path, form: As, warnings: &mut Vec<String>) {
    locate_in(blocks, None, &Search { root, form }, warnings);
}

struct Search<'a> {
    root: &'a Path,
    form: As,
}

/// `outer` is the piece around `blocks`, for those that don't say which file they're from, as the
/// ones in an AsciiDoc table cell (`a|`) don't.
fn locate_in(
    blocks: &mut [Block],
    outer: Option<&str>,
    search: &Search,
    warnings: &mut Vec<String>,
) {
    for block in blocks {
        let piece = piece_of(&block.locations()).or_else(|| outer.map(str::to_string));
        match block {
            Block::BlockMacro(image) if matches!(image.name, BlockMacroName::Image) => {
                set(&mut image.target, piece.as_deref(), search, warnings);
            }
            Block::Section(section) => {
                locate_in(&mut section.blocks, piece.as_deref(), search, warnings)
            }
            Block::ParentBlock(parent) => {
                locate_in(&mut parent.blocks, piece.as_deref(), search, warnings)
            }
            Block::List(list) => locate_in(&mut list.items, piece.as_deref(), search, warnings),
            Block::DList(list) => locate_in(&mut list.items, piece.as_deref(), search, warnings),
            Block::ListItem(item) => {
                locate_in(&mut item.blocks, piece.as_deref(), search, warnings)
            }
            Block::DListItem(item) => {
                locate_in(&mut item.blocks, piece.as_deref(), search, warnings)
            }
            Block::TableCell(cell) => {
                locate_inlines(&mut cell.inlines, piece.as_deref(), search, warnings);
                // What an AsciiDoc cell (`a|`) holds.
                locate_in(&mut cell.blocks, piece.as_deref(), search, warnings);
            }
            Block::LeafBlock(leaf) => {
                locate_inlines(leaf.inlines_mut(), piece.as_deref(), search, warnings)
            }
            _ => {}
        }
    }
}

fn locate_inlines(
    inlines: &mut [Inline],
    outer: Option<&str>,
    search: &Search,
    warnings: &mut Vec<String>,
) {
    for inline in inlines {
        let piece = piece_of(&inline.locations()).or_else(|| outer.map(str::to_string));
        match inline {
            Inline::InlineSpan(span) => locate_inlines(&mut span.inlines, outer, search, warnings),
            Inline::InlineRef(image) if matches!(image.variant, InlineRefVariant::Image) => {
                set(&mut image.target, piece.as_deref(), search, warnings);
            }
            Inline::InlineRef(link) => locate_inlines(&mut link.inlines, outer, search, warnings),
            _ => {}
        }
    }
}

fn set(target: &mut String, piece: Option<&str>, search: &Search, warnings: &mut Vec<String>) {
    let root = search.root;
    let folder = piece.and_then(folder_of).unwrap_or(root);
    let found = match find_image(target, folder, root) {
        Image::Found(url) if search.form == As::Url => Some(url),
        Image::Found(_) => find_file(target, folder, root).map(|path| path.display().to_string()),
        Image::Missing => {
            let name = name_of(piece, root);
            warnings.push(format!("{name}: there's no image {target}"));
            None
        }
        Image::Elsewhere => None,
    };
    if let Some(found) = found {
        *target = found;
    }
}

/// The piece something is in: the outermost of the files included to get to it.
fn piece_of(locations: &[Location]) -> Option<String> {
    locations.first()?.file.first().cloned()
}

fn folder_of(piece: &str) -> Option<&Path> {
    Path::new(piece).parent()
}

fn name_of(piece: Option<&str>, root: &Path) -> String {
    let piece = Path::new(piece.unwrap_or_default());
    piece
        .strip_prefix(root)
        .unwrap_or(piece)
        .display()
        .to_string()
}
