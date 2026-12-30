//! Statuses: an ordered set of names. A project can replace those of its pieces in its manifest.
//! Those of projects themselves are fixed.

/// The statuses of a project whose manifest doesn't list its own.
pub const DEFAULT_STATUSES: [&str; 3] = ["drafting", "revision", "done"];

/// The statuses a project itself can have.
pub const PROJECT_STATUSES: [&str; 4] = ["active", "hold", "review", "done"];

/// A project's statuses, in order. Never empty. The first is what a piece with no status (or an
/// unknown one) counts as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statuses(Vec<String>);

impl Default for Statuses {
    fn default() -> Self {
        Statuses(DEFAULT_STATUSES.map(String::from).to_vec())
    }
}

impl Statuses {
    /// Those of projects, as opposed to pieces.
    pub fn of_projects() -> Statuses {
        Statuses(PROJECT_STATUSES.map(String::from).to_vec())
    }

    /// Validates a list of names. Names are trimmed and compared without regard to case.
    pub fn new(names: impl IntoIterator<Item = String>) -> Result<Statuses, String> {
        let mut out = Statuses(Vec::new());
        for name in names {
            let name = name.trim();
            if name.is_empty() {
                return Err("cannot contain an empty name".to_string());
            }
            // A status is written on one header line, and a trailing `\` would continue it.
            if name.contains(char::is_control) || name.ends_with('\\') {
                return Err(format!(
                    "has a name that can't be written to a piece: {name:?}"
                ));
            }
            if out.parse(name).is_some() {
                return Err(format!("lists `{name}` more than once"));
            }
            out.0.push(name.to_string());
        }
        if out.0.is_empty() {
            return Err("needs at least one status".to_string());
        }
        Ok(out)
    }

    /// The status matching `value` (trimmed, any case), spelled as the project spells it.
    pub fn parse(&self, value: &str) -> Option<&str> {
        let wanted = value.trim().to_lowercase();
        self.iter().find(|name| name.to_lowercase() == wanted)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&str> {
        self.0.get(index).map(String::as_str)
    }

    pub fn position(&self, name: &str) -> Option<usize> {
        self.iter().position(|n| n == name)
    }

    pub fn first(&self) -> &str {
        &self.0[0]
    }

    /// The status after `current`, wrapping from the last to the first.
    pub fn next(&self, current: &str) -> &str {
        let next = self.position(current).map_or(0, |i| (i + 1) % self.len());
        &self.0[next]
    }

    /// `drafting, revision or done`
    pub fn choices(&self) -> String {
        match self.0.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => self.0.join(", "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statuses(names: &[&str]) -> Result<Statuses, String> {
        Statuses::new(names.iter().map(|n| n.to_string()))
    }

    #[test]
    fn parses_known_values() {
        let s = Statuses::default();
        assert_eq!(s.parse("drafting"), Some("drafting"));
        assert_eq!(s.parse(" Revision "), Some("revision"));
        assert_eq!(s.parse("DONE"), Some("done"));
        assert_eq!(s.parse("idea"), None);
        assert_eq!(s.parse(""), None);
        assert_eq!(s.choices(), "drafting, revision or done");
    }

    #[test]
    fn keeps_custom_names_and_order() {
        let s = statuses(&["Idea", " first draft ", "sent"]).unwrap();
        assert_eq!(
            s.iter().collect::<Vec<_>>(),
            ["Idea", "first draft", "sent"]
        );
        assert_eq!(s.parse("idea"), Some("Idea"));
        assert_eq!(s.first(), "Idea");
    }

    #[test]
    fn cycles() {
        let s = Statuses::default();
        assert_eq!(s.next("drafting"), "revision");
        assert_eq!(s.next("done"), "drafting");
        assert_eq!(statuses(&["only"]).unwrap().next("only"), "only");
    }

    #[test]
    fn rejects_bad_lists() {
        assert!(statuses(&[]).is_err());
        assert!(statuses(&["a", " "]).is_err());
        assert!(statuses(&["a", "A"]).is_err());
        assert!(statuses(&["a\nb"]).is_err());
        assert!(statuses(&["a \\"]).is_err());
    }
}
