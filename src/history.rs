//! The progress log, `.project.log`: an append-only plain-text record of word counts.
//!
//! Each line is tab-separated, starting with the time it was written:
//!
//! ```text
//! 2026-12-24T22:00:00-06:00  count   1234  01-arrival.adoc
//! 2026-12-25T09:30:00-06:00  rename  01-arrival.adoc  01-landing.adoc
//! ```
//!
//! A count is only written when it differs from the piece's last one. Lines that can't be read
//! are skipped, so a hand edit can't break the history.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::project::Project;
use crate::write::{ProjectLock, WriteError, atomic_write};

pub const LOG_NAME: &str = ".project.log";

/// The counts recorded for each piece, oldest first, under its current name.
#[derive(Debug, Default)]
pub struct History {
    counts: HashMap<String, Vec<(Timestamp, usize)>>,
}

impl History {
    /// The project's history. A missing or unreadable log is an empty one.
    pub fn load(root: &Path) -> History {
        History::parse(&fs::read_to_string(root.join(LOG_NAME)).unwrap_or_default())
    }

    pub fn parse(text: &str) -> History {
        let mut history = History::default();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let (Some(at), Some(kind), Some(a), Some(b)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let Ok(at) = at.parse::<Timestamp>() else {
                continue;
            };
            match kind {
                "count" => {
                    if let Ok(words) = a.parse() {
                        let series = history.counts.entry(b.to_string()).or_default();
                        series.push((at, words));
                    }
                }
                "rename" => {
                    if let Some(series) = history.counts.remove(a) {
                        history.counts.insert(b.to_string(), series);
                    }
                }
                _ => {}
            }
        }
        history
    }

    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    /// The count of `file` as `start` began: the last one recorded before that day, or failing
    /// that the first one recorded at all. `None` if it has never been recorded.
    pub fn baseline(&self, file: &str, start: Date) -> Option<usize> {
        let series = self.of(file);
        series
            .iter()
            .rev()
            .find(|(at, _)| local_date(*at) < start)
            .or_else(|| series.first())
            .map(|(_, words)| *words)
    }

    /// The day of the earliest record.
    pub fn first_day(&self) -> Option<Date> {
        self.counts
            .values()
            .filter_map(|series| series.first())
            .map(|(at, _)| local_date(*at))
            .min()
    }

    /// The counts recorded for `file`, oldest first.
    pub fn of(&self, file: &str) -> &[(Timestamp, usize)] {
        self.counts.get(file).map_or(&[], Vec::as_slice)
    }
}

/// Today, where the computer is.
pub fn today() -> Date {
    local_date(Timestamp::now())
}

fn local_date(at: Timestamp) -> Date {
    at.to_zoned_datetime(TimeZone::system()).date()
}

/// Records the count of every piece whose count has changed since it was last recorded.
pub fn record(project: &Project) -> Result<(), WriteError> {
    let _lock = ProjectLock::acquire(&project.root)?;
    let history = History::load(&project.root);
    let at = now();
    let mut done = Vec::new();
    let lines: Vec<String> = project
        .pieces
        .iter()
        .filter_map(|p| {
            let words = p.words?;
            let changed = history.of(&p.file).last().is_none_or(|(_, w)| *w != words);
            let new = !done.contains(&&p.file);
            done.push(&p.file);
            (changed && new).then(|| format!("{at}\tcount\t{words}\t{}", p.file))
        })
        .collect();
    append(&project.root, &lines)
}

/// Notes that a piece's history now goes by `new`. The caller holds the project lock.
pub(crate) fn record_rename(root: &Path, old: &str, new: &str) -> Result<(), WriteError> {
    if History::load(root).of(old).is_empty() {
        return Ok(());
    }
    append(root, &[format!("{}\trename\t{old}\t{new}", now())])
}

/// The local time with its offset, to the second.
fn now() -> String {
    let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
    now.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn append(root: &Path, lines: &[String]) -> Result<(), WriteError> {
    if lines.is_empty() {
        return Ok(());
    }
    let path = root.join(LOG_NAME);
    let mut text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // Better to record nothing than to replace a log that can't be read.
        Err(source) => return Err(WriteError::Io { path, source }),
    };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    let existing = path.exists().then_some(path.as_path());
    atomic_write(&path, text.as_bytes(), existing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_follows_renames_and_skips_bad_lines() {
        let history = History::parse(
            "2026-12-01T10:00:00-06:00\tcount\t10\ta.adoc\n\
             nonsense\n\
             2026-12-02T10:00:00-06:00\trename\ta.adoc\tb.adoc\n\
             2026-12-03T10:00:00-06:00\tcount\tlots\tb.adoc\n\
             2026-12-03T10:00:00-06:00\tcount\t25\tb.adoc\n",
        );
        let words: Vec<_> = history.of("b.adoc").iter().map(|(_, w)| *w).collect();
        assert_eq!(words, [10, 25]);
        assert!(history.of("a.adoc").is_empty());
    }
}
