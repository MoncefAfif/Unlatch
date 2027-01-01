//! One query language for the catalog, command palette and disk dashboard.
//! Only displayed metadata is searched. Never match a hidden command line.
use super::Program;
use std::cmp::Ordering;

#[derive(Debug)]
enum Term {
    Any(String),
    Field(usize, String),
    PerUser(bool),
    Missing(usize),
    UnknownSize,
    Size(Ordering, bool, u64),
}

impl Term {
    fn parse(word: String) -> Self {
        match word.as_str() {
            "scope:user" => return Self::PerUser(true),
            "scope:system" => return Self::PerUser(false),
            "missing:publisher" => return Self::Missing(1),
            "missing:version" => return Self::Missing(2),
            "missing:path" => return Self::Missing(3),
            "missing:date" => return Self::Missing(4),
            "size:unknown" | "missing:size" => return Self::UnknownSize,
            _ => {}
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
    pub(crate) fn size_filter(word: &str) -> bool {
        !word.starts_with('"')
            && matches!(
                Term::parse(word.replace('"', "").to_ascii_lowercase()),
                Term::Size(..) | Term::UnknownSize
            )
    }

    // Preserve the user's original spelling and quoted phrases when toggling
    // a shortcut. A field-like word inside a quoted name is literal text.
    pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
        let mut quoted = false;
        text.split(move |ch: char| {
            if ch == '"' {
                quoted = !quoted;
            }
            !quoted && ch.is_whitespace()
        })
        .filter(|s| !s.is_empty())
    }

    pub(crate) fn new(text: &str) -> Self {
        let phrase = text.trim().to_lowercase().replace('/', "\\");
        let mut terms: Vec<_> = Self::words(&phrase)
            .filter_map(|word| {
                let value = word.replace('"', "");
                (!value.is_empty()).then(|| {
                    if word.starts_with('"') {
                        Term::Any(value)
                    } else {
                        Term::parse(value)
                    }
                })
            })
            .collect();
        // Quoting without entering a term must not select every app.
        if terms.is_empty() && !phrase.is_empty() {
            terms.push(Term::Any(phrase));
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
            Term::PerUser(per_user) => app.per_user == *per_user,
            Term::Missing(4) => app.installed.trim().is_empty(),
            Term::Missing(i) => fields[*i].trim().is_empty(),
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
    fn scope_and_missing_fields_combine_with_terms_and_size() {
        let mut app = fixture();
        app.publisher = "  ".into();
        for query in [
            "scope:SYSTEM size:>=1GB missing:publisher",
            "missing:date studio",
        ] {
            assert!(AppSearch::new(query).rank(&app).is_some(), "{query}");
        }
        for query in [
            "scope:user",
            "missing:version",
            "missing:path",
            "missing:size",
            r#""""#,
        ] {
            assert!(AppSearch::new(query).rank(&app).is_none(), "{query}");
        }
        let user = Program {
            per_user: true,
            ..Default::default()
        };
        assert!(
            AppSearch::new("scope:user missing:path missing:version missing:size")
                .rank(&user)
                .is_some()
        );
        assert!(AppSearch::new("scope:system").rank(&user).is_none());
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
