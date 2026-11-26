//! Piece status: a fixed set of three values.

use std::fmt;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Drafting,
    Revision,
    Done,
}

impl Status {
    pub const ALL: [Status; 3] = [Status::Drafting, Status::Revision, Status::Done];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Drafting => "drafting",
            Status::Revision => "revision",
            Status::Done => "done",
        }
    }

    /// Parses an exact (trimmed, case-insensitive) status value.
    pub fn parse(s: &str) -> Option<Status> {
        let s = s.trim();
        Status::ALL
            .into_iter()
            .find(|st| st.as_str().eq_ignore_ascii_case(s))
    }

    /// The next status in the cycle drafting → revision → done → drafting.
    pub fn next(self) -> Status {
        match self {
            Status::Drafting => Status::Revision,
            Status::Revision => Status::Done,
            Status::Done => Status::Drafting,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_values() {
        assert_eq!(Status::parse("drafting"), Some(Status::Drafting));
        assert_eq!(Status::parse(" Revision "), Some(Status::Revision));
        assert_eq!(Status::parse("DONE"), Some(Status::Done));
        assert_eq!(Status::parse("idea"), None);
        assert_eq!(Status::parse(""), None);
    }

    #[test]
    fn cycles() {
        assert_eq!(Status::Drafting.next(), Status::Revision);
        assert_eq!(Status::Done.next(), Status::Drafting);
    }
}
