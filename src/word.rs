//! What a project calls its pieces: files, chapters, poems. It only changes what's shown, never
//! the names of commands, manifest keys or JSON.

use serde::Serialize;
use toml_edit::{Array, Item, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Word {
    pub one: String,
    pub many: String,
}

impl Default for Word {
    fn default() -> Self {
        Word {
            one: "piece".to_string(),
            many: "pieces".to_string(),
        }
    }
}

impl Word {
    /// Reads `"file"`, or `["opus", "opera"]` for a word with a plural of its own.
    pub fn parse(item: &Item) -> Result<Word, String> {
        const WRONG: &str = "must be a word, like \"file\", or one and its plural, like \
                             [\"opus\", \"opera\"]";
        let tidy = |text: Option<&str>| {
            text.map(str::trim)
                .filter(|t| !t.is_empty() && !t.contains(char::is_control))
                .map(str::to_string)
                .ok_or_else(|| WRONG.to_string())
        };
        if let Some(pair) = item.as_array() {
            if pair.len() != 2 {
                return Err(WRONG.to_string());
            }
            return Ok(Word {
                one: tidy(pair.get(0).and_then(|v| v.as_str()))?,
                many: tidy(pair.get(1).and_then(|v| v.as_str()))?,
            });
        }
        let one = tidy(item.as_str())?;
        let lower = one.to_lowercase();
        // Most likely a plural, which would come out as "fileses".
        if lower.ends_with('s') && !lower.ends_with("ss") {
            return Err(format!(
                "must be the word for one, like \"file\". If `{one}` is, give its plural too: \
                 [\"{one}\", \"...\"]"
            ));
        }
        let many = plural(&one);
        Ok(Word { one, many })
    }

    /// As `parse` reads it.
    pub fn to_value(&self) -> Value {
        if plural(&self.one) == self.many {
            self.one.as_str().into()
        } else {
            [&self.one, &self.many]
                .into_iter()
                .collect::<Array>()
                .into()
        }
    }

    /// `1 file`, `3 files`
    pub fn count(&self, n: usize) -> String {
        format!("{n} {}", if n == 1 { &self.one } else { &self.many })
    }

    /// `a file`, `an essay`
    pub fn a(&self) -> String {
        let lower = self.one.to_lowercase();
        let vowel = lower.starts_with(['a', 'e', 'i', 'o', 'u']) && !lower.starts_with("uni");
        format!("{} {}", if vowel { "an" } else { "a" }, self.one)
    }
}

fn plural(one: &str) -> String {
    let lower = one.to_lowercase();
    let ends = |endings: &[&str]| endings.iter().any(|e| lower.ends_with(e));
    if ends(&["ss", "x", "z", "ch", "sh"]) {
        format!("{one}es")
    } else if ends(&["y"]) && !ends(&["ay", "ey", "oy", "uy"]) {
        format!("{}ies", &one[..one.len() - 1])
    } else {
        format!("{one}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(source: &str) -> Result<Word, String> {
        let doc: toml_edit::DocumentMut = format!("w = {source}").parse().unwrap();
        Word::parse(&doc["w"])
    }

    #[test]
    fn makes_plurals() {
        for (one, many) in [
            ("file", "files"),
            ("story", "stories"),
            ("essay", "essays"),
            ("sketch", "sketches"),
            ("Chapter", "Chapters"),
        ] {
            assert_eq!(word(&format!("\"{one}\"")).unwrap().many, many);
        }
        assert_eq!(word("[\"opus\", \"opera\"]").unwrap().many, "opera");
    }

    #[test]
    fn writes_what_it_reads() {
        for source in ["\"file\"", "[\"opus\", \"opera\"]"] {
            assert_eq!(word(source).unwrap().to_value().to_string(), source);
        }
    }

    #[test]
    fn counts_and_takes_an_article() {
        let essay = word("\"essay\"").unwrap();
        assert_eq!(essay.count(1), "1 essay");
        assert_eq!(essay.count(0), "0 essays");
        assert_eq!(essay.a(), "an essay");
        assert_eq!(word("\"unit\"").unwrap().a(), "a unit");
        assert_eq!(Word::default().a(), "a piece");
    }

    #[test]
    fn rejects_what_isnt_a_word_for_one() {
        for bad in [
            "3",
            "\"\"",
            "\" \"",
            "\"files\"",
            "[\"file\"]",
            "[1, 2]",
            "\"a\\nb\"",
        ] {
            assert!(word(bad).is_err(), "{bad}");
        }
    }
}
