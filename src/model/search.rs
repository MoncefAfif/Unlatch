//! One query language for the catalog, command palette and disk dashboard.
//! Only displayed metadata is searched. Never match a hidden command line.
use super::Program;
use std::cmp::Ordering;

#[derive(Debug)]
enum Term {
    Any(String),
    Field(usize, String),
    UnknownSize,
    Size(Ordering, bool, u64),
}

impl Term {
    fn parse(word: String) -> Self {
        if word == "size:unknown" {
            return Self::UnknownSize;
        }
        if let Some(value) = word.strip_prefix("size:")
            && let Some(term) = Self::size(value)
        {
            return term;
        }
        for (index, prefix) in ["name:", "publisher:", "version:", "path:"]
            .iter()
            .enumerate()
        {
            if let Some(value) = word.strip_prefix(prefix)
                && !value.is_empty()
            {
                return Self::Field(index, value.to_owned());
            }
        }
        Self::Any(word)
    }

    fn size(value: &str) -> Option<Self> {
        let (op, threshold) = value.split_at_checked(value.find(|c: char| c.is_ascii_digit())?)?;
        let (order, inclusive) = match op {
            ">" | ">=" => (Ordering::Greater, op == ">="),
            "<" | "<=" => (Ordering::Less, op == "<="),
            "=" | "" => (Ordering::Equal, true),
            _ => return None,
        };
        let (number, unit) = threshold.split_at(
            threshold
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(threshold.len()),
        );
        let factor = match unit {
            "kb" | "kib" | "" => 1,
            "mb" | "mib" => 1024,
            "gb" | "gib" => 1024 * 1024,
            "tb" | "tib" => 1024 * 1024 * 1024,
            _ => return None,
        };
        Some(Self::Size(
            order,
            inclusive,
            number.parse::<u64>().ok()?.checked_mul(factor)?,
        ))
    }
}

pub(crate) struct AppSearch {
    terms: Vec<Term>,
    phrase: String,
}

impl AppSearch {
    pub(crate) fn new(text: &str) -> Self {
        let phrase = text.trim().to_lowercase().replace('/', "\\");
        let mut terms = Vec::new();
        let mut quoted = false;
        let mut word = String::new();
        for ch in phrase.chars() {
            if ch == '"' {
                quoted = !quoted;
            } else if !quoted && ch.is_whitespace() {
                if !word.is_empty() {
                    terms.push(Term::parse(std::mem::take(&mut word)));
                }
            } else {
                word.push(ch);
            }
        }
        if !word.is_empty() {
            terms.push(Term::parse(word));
        }
        let phrase = terms
            .iter()
            .filter_map(|term| match term {
                Term::Any(text) | Term::Field(0, text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        Self { terms, phrase }
    }

    /// A smaller score is a stronger name match. Empty searches avoid all
    /// per-app allocations on startup and refresh.
    pub(crate) fn rank(&self, app: &Program) -> Option<u8> {
        if self.terms.is_empty() {
            return Some(0);
        }
        let fields = [&app.name, &app.publisher, &app.version, &app.location];
        let mut values: [Option<String>; 4] = Default::default();
        let mut contains = |i: usize, needle: &str| {
            values[i]
                .get_or_insert_with(|| {
                    let value = fields[i].to_lowercase();
                    if value.contains('/') {
                        value.replace('/', "\\")
                    } else {
                        value
                    }
                })
                .contains(needle)
        };
        let matched = self.terms.iter().all(|term| match term {
            Term::Any(word) => (0..4).any(|i| contains(i, word)),
            Term::Field(i, word) => contains(*i, word),
            Term::UnknownSize => app.size_kb == 0,
            Term::Size(order, inclusive, kb) => {
                app.size_kb != 0
                    && (app.size_kb.cmp(kb) == *order || (*inclusive && app.size_kb == *kb))
            }
        });
        if !matched {
            return None;
        }
        Some(match &values[0] {
            Some(name) if name == &self.phrase => 0,
            Some(name) if name.starts_with(&self.phrase) => 1,
            Some(name) if name.contains(&self.phrase) => 2,
            _ => 3,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Program {
        Program {
            name: "Café Studio".into(),
            version: "3.11".into(),
            location: r"C:\Program Files\ArcTools".into(),
            publisher: "North Lab".into(),
            command: "do-not-search.exe".into(),
            size_kb: 1024 * 1024,
            ..Default::default()
        }
    }

    #[test]
    fn phrases_match_one_field_and_words_can_span_fields() {
        let app = fixture();
        for query in [
            "STUDio North 3.11",
            r#"publisher:"NORTH LAB" version:3.1"#,
            r#"path:"C:/Program Files" café"#,
            " name:café  arctools ",
        ] {
            assert!(AppSearch::new(query).rank(&app).is_some(), "{query}");
        }
        for query in [
            r#""studio north""#,
            "publisher:studio",
            "do-not-search",
            "name:arctools",
        ] {
            assert!(AppSearch::new(query).rank(&app).is_none(), "{query}");
        }
        assert_eq!(AppSearch::new(r#""CAFÉ STUDIO""#).rank(&app), Some(0));
        assert_eq!(
            AppSearch::new(r#"name:"CAFÉ STUDIO" size:>=1GB publisher:north"#).rank(&app),
            Some(0)
        );
    }

    #[test]
    fn size_filters_preserve_unknowns_and_reject_overflows() {
        let app = fixture();
        let unknown = Program::default();
        for query in [
            "size:>=1gb",
            "size:1024MiB",
            "size:>1000mb size:<=1GB",
            "size:<2tb",
        ] {
            let search = AppSearch::new(query);
            assert!(search.rank(&app).is_some(), "{query}");
            assert!(search.rank(&unknown).is_none(), "{query}");
        }
        for query in [
            "size:<1gb",
            "size:>1gb",
            "size:>=1lightyear",
            "size:<18446744073709551615tb",
            "size:unknown",
        ] {
            assert!(AppSearch::new(query).rank(&app).is_none(), "{query}");
        }
        assert!(AppSearch::new("size:unknown").rank(&unknown).is_some());
    }
}
