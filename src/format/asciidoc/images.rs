//! Finding the images of the pieces in a build, each from its own piece's folder.

use std::path::Path;

use asciidocr::graph::blocks::{Block, BlockMacroName};
use asciidocr::graph::inlines::{Inline, InlineRefVariant};
use asciidocr::graph::location::Location;

use crate::volksbuch::{Image, find_image};

/// Gives each image in `blocks` its full path. An image that isn't in its piece's folder or in
/// `root` is left as it is, with a warning.
///
/// `asciidocr` doesn't yet let the text of a paragraph be changed, so an image inside one has to
/// be found from `root`, and there's a warning if it isn't
/// (<https://github.com/delfanbaum/asciidocr/issues/53>).
pub(super) fn locate(blocks: &mut [Block], root: &Path, warnings: &mut Vec<String>) {
    for block in blocks {
        let piece = piece_of(&block.locations());
        match block {
            Block::BlockMacro(image) if matches!(image.name, BlockMacroName::Image) => {
                set(&mut image.target, piece.as_deref(), root, warnings);
            }
            Block::Section(section) => locate(&mut section.blocks, root, warnings),
            Block::ParentBlock(parent) => locate(&mut parent.blocks, root, warnings),
            Block::List(list) => locate(&mut list.items, root, warnings),
            Block::DList(list) => locate(&mut list.items, root, warnings),
            Block::ListItem(item) => locate(&mut item.blocks, root, warnings),
            Block::DListItem(item) => locate(&mut item.blocks, root, warnings),
            Block::TableCell(cell) => locate_inlines(&mut cell.inlines, root, warnings),
            Block::LeafBlock(leaf) => check(&leaf.inlines(), root, warnings),
            _ => {}
        }
    }
}

fn locate_inlines(inlines: &mut [Inline], root: &Path, warnings: &mut Vec<String>) {
    for inline in inlines {
        let piece = piece_of(&inline.locations());
        match inline {
            Inline::InlineSpan(span) => locate_inlines(&mut span.inlines, root, warnings),
            Inline::InlineRef(image) if matches!(image.variant, InlineRefVariant::Image) => {
                set(&mut image.target, piece.as_deref(), root, warnings);
            }
            Inline::InlineRef(link) => locate_inlines(&mut link.inlines, root, warnings),
            _ => {}
        }
    }
}

/// Warns about the images in a paragraph that can't be found from `root`.
fn check(inlines: &[Inline], root: &Path, warnings: &mut Vec<String>) {
    for inline in inlines {
        match inline {
            Inline::InlineSpan(span) => check(&span.inlines, root, warnings),
            Inline::InlineRef(image) if matches!(image.variant, InlineRefVariant::Image) => {
                let target = &image.target;
                if find_image(target, root, root) != Image::Missing {
                    continue;
                }
                let piece = piece_of(&inline.locations());
                let name = name_of(piece.as_deref(), root);
                let beside = piece.as_deref().and_then(folder_of);
                warnings.push(match beside.map(|dir| find_image(target, dir, root)) {
                    Some(Image::Found(_)) => format!(
                        "{name}: the image {target} is inside a paragraph, so its path has to \
                         start from the project's folder"
                    ),
                    _ => format!("{name}: there's no image {target}"),
                });
            }
            Inline::InlineRef(link) => check(&link.inlines, root, warnings),
            _ => {}
        }
    }
}

fn set(target: &mut String, piece: Option<&str>, root: &Path, warnings: &mut Vec<String>) {
    let folder = piece.and_then(folder_of).unwrap_or(root);
    match find_image(target, folder, root) {
        Image::Found(url) => *target = url,
        Image::Missing => warnings.push(format!(
            "{}: there's no image {target}",
            name_of(piece, root)
        )),
        Image::Elsewhere => {}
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
