//! How much has been written over a period, and the pace a deadline asks for.
//!
//! Changes are net, from the progress log's counts to the counts now, over the pieces that are
//! currently included. Cutting or excluding a piece isn't counted as negative progress.

use jiff::civil::Date;
use serde::{Serialize, Serializer};

use crate::history::History;
use crate::project::{Piece, Project};

#[derive(Debug, Clone, Serialize)]
pub struct Period {
    /// The first day of the period.
    #[serde(serialize_with = "as_text")]
    pub since: Date,
    pub change: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PieceProgress {
    pub file: String,
    pub change: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pace {
    #[serde(serialize_with = "as_text")]
    pub deadline: Date,
    /// Days left to write in, today included. Zero or less once the deadline has passed.
    pub days_left: i64,
    pub words_left: usize,
    /// `None` when there is nothing left to do, or no days left to do it in.
    pub words_per_day: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub title: String,
    pub words: usize,
    pub target: Option<u64>,
    pub today: Period,
    pub week: Period,
    /// The period asked for, if one was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<Period>,
    /// The pieces that changed in the custom period, or else this week.
    pub pieces: Vec<PieceProgress>,
    /// Set when the project has both a target and a deadline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pace: Option<Pace>,
    /// The day of the first record: no period can see further back.
    #[serde(serialize_with = "as_optional_text")]
    pub records_from: Option<Date>,
}

fn as_text<S: Serializer>(date: &Date, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(date)
}

pub(crate) fn as_optional_text<S: Serializer>(
    date: &Option<Date>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => serializer.collect_str(date),
        None => serializer.serialize_none(),
    }
}

/// The Monday of the week `day` is in.
pub fn week_start(mut day: Date) -> Date {
    for _ in 0..day.weekday().to_monday_zero_offset() {
        day = day.yesterday().unwrap_or(day);
    }
    day
}

fn included(project: &Project) -> impl Iterator<Item = (&Piece, usize)> {
    project
        .pieces
        .iter()
        .filter(|p| !p.excluded)
        .filter_map(|p| Some((p, p.words?)))
}

/// Net words written in each included piece since `start` began. Unrecorded pieces show none.
fn changes(project: &Project, history: &History, start: Date) -> Vec<PieceProgress> {
    included(project)
        .map(|(piece, words)| PieceProgress {
            file: piece.file.clone(),
            change: history
                .baseline(&piece.file, start)
                .map_or(0, |then| words as i64 - then as i64),
        })
        .collect()
}

/// The project's net change since `start` began.
pub fn change_since(project: &Project, history: &History, start: Date) -> i64 {
    changes(project, history, start)
        .iter()
        .map(|p| p.change)
        .sum()
}

fn pace(words: usize, target: u64, deadline: Date, today: Date) -> Pace {
    let days_left = today
        .until(deadline)
        .map_or(0, |span| i64::from(span.get_days()) + 1);
    let words_left = usize::try_from(target)
        .unwrap_or(usize::MAX)
        .saturating_sub(words);
    let words_per_day =
        (words_left > 0 && days_left > 0).then(|| words_left.div_ceil(days_left as usize));
    Pace {
        deadline,
        days_left,
        words_left,
        words_per_day,
    }
}

pub fn progress(
    project: &Project,
    history: &History,
    today: Date,
    since: Option<Date>,
) -> Progress {
    let period = |start| Period {
        since: start,
        change: change_since(project, history, start),
    };
    let words = project.rollup().words;
    let mut pieces = changes(project, history, since.unwrap_or_else(|| week_start(today)));
    pieces.retain(|p| p.change != 0);
    Progress {
        title: project.title.clone(),
        words,
        target: project.target,
        today: period(today),
        week: period(week_start(today)),
        custom: since.map(period),
        pieces,
        pace: project
            .target
            .zip(project.manifest.deadline)
            .map(|(target, deadline)| pace(words, target, deadline, today)),
        records_from: history.first_day(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    #[test]
    fn weeks_start_on_monday() {
        // 2026-12-24 is a Thursday.
        assert_eq!(week_start(day("2026-12-24")), day("2026-12-21"));
        assert_eq!(week_start(day("2026-12-21")), day("2026-12-21"));
        assert_eq!(week_start(day("2027-01-03")), day("2026-12-28"));
    }

    #[test]
    fn pace_counts_today_and_rounds_up() {
        let p = pace(100, 1000, day("2027-01-02"), day("2026-12-31"));
        assert_eq!((p.days_left, p.words_per_day), (3, Some(300)));
        let p = pace(99, 1000, day("2027-01-02"), day("2026-12-31"));
        assert_eq!(p.words_per_day, Some(301));
        assert_eq!(
            pace(0, 10, day("2026-01-01"), day("2026-01-01")).days_left,
            1
        );
        assert_eq!(
            pace(0, 10, day("2026-01-01"), day("2026-01-02")).words_per_day,
            None
        );
        assert_eq!(
            pace(20, 10, day("2027-01-01"), day("2026-01-02")).words_left,
            0
        );
    }

    #[test]
    fn a_baseline_is_the_last_count_before_the_period() {
        let history = History::parse(
            "2026-12-01T12:00:00Z\tcount\t10\ta\n\
             2026-12-10T12:00:00Z\tcount\t30\ta\n\
             2026-12-20T12:00:00Z\tcount\t70\ta\n",
        );
        assert_eq!(history.baseline("a", day("2026-12-15")), Some(30));
        assert_eq!(history.baseline("a", day("2026-11-01")), Some(10));
        assert_eq!(history.baseline("b", day("2026-12-15")), None);
    }
}
