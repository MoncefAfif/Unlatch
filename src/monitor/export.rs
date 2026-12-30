//! Export the visible before/after comparison only. Names are opt-in for
//! each save. Neither registration IDs nor live events enter this report.
use super::{Comparison, TITLES};
use crate::cli;
use egui::{Label, RichText, ScrollArea, TextStyle, Ui};
use serde::Serialize;
use std::{fmt::Write, path::Path, sync::Arc};

#[derive(Clone, Copy)]
pub(crate) enum Format {
    Csv,
    Json,
}
impl Format {
    pub(crate) fn ext(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Csv => "Export CSV",
            Self::Json => "Export JSON",
        }
    }
}

#[derive(Serialize)]
struct Change<'a> {
    kind: &'static str,
    before: Option<&'a str>,
    after: Option<&'a str>,
}

#[derive(Serialize)]
struct Group<'a> {
    source: &'static str,
    before_count: usize,
    after_count: usize,
    before_complete: bool,
    after_complete: bool,
    changes: Vec<Change<'a>>,
}

#[derive(Serialize)]
struct Report<'a> {
    before_unix_s: u64,
    after_unix_s: u64,
    names_redacted: bool,
    sources: Vec<Group<'a>>,
}

impl Comparison {
    fn report(&self, names: bool) -> Result<Report<'_>, String> {
        let after_unix_s = self.after.ok_or("Compare snapshots before exporting.")?;
        let mut sources = Vec::with_capacity(TITLES.len());
        for (source, group) in TITLES.into_iter().zip(&self.groups) {
            let mut changes = Vec::with_capacity(group.count());
            // Omit all variable labels by default, including versions. An
            // arbitrary display name or version can itself contain a path.
            fn label(s: &str, names: bool) -> &str {
                if names { s } else { "[redacted]" }
            }
            if !group.partial() {
                for added in &group.added {
                    changes.push(Change {
                        kind: "added",
                        before: None,
                        after: Some(label(added, names)),
                    });
                }
                for removed in &group.removed {
                    changes.push(Change {
                        kind: "removed",
                        before: Some(label(removed, names)),
                        after: None,
                    });
                }
                for (old, new) in &group.changed {
                    changes.push(Change {
                        kind: "changed",
                        before: Some(label(old, names)),
                        after: Some(label(new, names)),
                    });
                }
            }
            sources.push(Group {
                source,
                before_count: group.before,
                after_count: group.after.ok_or("Compare snapshots before exporting.")?,
                before_complete: !group.before_partial,
                after_complete: !group.after_partial,
                changes,
            });
        }
        Ok(Report {
            before_unix_s: self.before,
            after_unix_s,
            names_redacted: !names,
            sources,
        })
    }

    pub(crate) fn preview(&self, format: Format, names: bool) -> Result<Preview, String> {
        let report = self.report(names)?;
        let text = match format {
            Format::Csv => report.csv(),
            Format::Json => serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
        };
        Ok(Preview::new(format, names, false, text))
    }
}

impl Report<'_> {
    fn csv(&self) -> String {
        let mut out = String::from(
            "\u{feff}before_unix_s,after_unix_s,names_redacted,source,before_count,after_count,before_complete,after_complete,kind,before,after\r\n",
        );
        for group in &self.sources {
            let prefix = format!(
                "{},{},{},{},{},{},{},{}",
                self.before_unix_s,
                self.after_unix_s,
                self.names_redacted,
                cli::cell(group.source),
                group.before_count,
                group.after_count,
                group.before_complete,
                group.after_complete
            );
            if group.changes.is_empty() {
                let kind = if group.before_complete && group.after_complete {
                    "unchanged"
                } else {
                    "incomplete"
                };
                write!(out, "{prefix},{kind},,\r\n").unwrap();
            }
            for row in &group.changes {
                write!(
                    out,
                    "{prefix},{},{},{}\r\n",
                    row.kind,
                    cli::cell(row.before.unwrap_or_default()),
                    cli::cell(row.after.unwrap_or_default())
                )
                .unwrap();
            }
        }
        out
    }
}

// Rendering a large comparison only touches visible lines. Saving writes the
// very same bytes, even if the current inventory has since changed.
#[derive(Clone)]
pub(crate) struct Preview {
    pub(crate) timeline: bool,
    pub(crate) format: Format,
    pub(crate) names: bool,
    data: Arc<(String, Vec<usize>)>,
}
impl Preview {
    pub(crate) fn new(format: Format, names: bool, timeline: bool, text: String) -> Self {
        let mut offsets = vec![0];
        offsets.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        if offsets.last() != Some(&text.len()) {
            offsets.push(text.len());
        }
        Self {
            format,
            names,
            timeline,
            data: Arc::new((text, offsets)),
        }
    }
    pub(crate) fn render(&self, ui: &mut Ui, height: f32) {
        let (text, offsets) = self.data.as_ref();
        let row_height = ui.text_style_height(&TextStyle::Monospace);
        ScrollArea::both()
            .id_salt(("comparison-preview", self.format.ext(), self.names))
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, offsets.len() - 1, |ui, rows| {
                for line in rows {
                    let content = text[offsets[line]..offsets[line + 1]]
                        .trim_end_matches(['\r', '\n'])
                        .trim_start_matches('\u{feff}');
                    ui.add(
                        Label::new(RichText::new(content).monospace())
                            .extend()
                            .selectable(true),
                    );
                }
            });
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(self.format.ext()))
        {
            return Err(format!("Choose a new .{} file.", self.format.ext()));
        }
        cli::save_new(&path, self.data.0.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::fixture;

    #[test]
    fn comparison_export_preserves_coverage_and_distinct_before_after_labels() {
        let sample = fixture(1, true);
        let preview = sample.preview(Format::Json, true).unwrap();
        let report: serde_json::Value = serde_json::from_str(&preview.data.0).unwrap();
        assert_eq!(report["before_unix_s"], 100);
        assert_eq!(report["after_unix_s"], 200);
        assert_eq!(report["names_redacted"], false);
        let sources = report["sources"].as_array().unwrap();
        assert_eq!(sources.len(), 6);
        let app = &sources[0]["changes"][0];
        assert_eq!(app["kind"], "changed");
        assert_eq!(app["before"], "Private → app  ·  1");
        assert_eq!(app["after"], "Private app  ·  2");
        assert_eq!(sources[1]["changes"][0]["kind"], "removed");
        assert_eq!(sources[2]["changes"][0]["kind"], "added");
        assert_eq!(sources[3]["before_complete"], false);
        assert_eq!(sources[3]["after_complete"], true);
        assert_eq!(sources[4]["after_complete"], false);
        assert!(sources[3]["changes"].as_array().unwrap().is_empty());
        assert!(!preview.data.0.contains("private-id") && !preview.data.0.contains("Unconfirmed"));
    }

    #[test]
    fn comparison_privacy_and_spreadsheet_output() {
        for format in [Format::Csv, Format::Json] {
            assert!(fixture(1, false).preview(format, false).is_err());
            let preview = fixture(1, true).preview(format, false).unwrap();
            assert!(!preview.data.0.contains("Private"));
            assert!(!preview.data.0.contains("private-id"));
            assert!(preview.data.0.contains("[redacted]"));
            assert!(preview.data.0.contains("changed"));
            assert_eq!(preview.data.1.last(), Some(&preview.data.0.len()));
        }
        let csv = fixture(1, true).preview(Format::Csv, true).unwrap();
        assert!(csv.data.0.contains("\"' =Private, \"\"name\"\"\""));
        assert!(csv.data.0.contains(",incomplete,,\r\n"));
        assert!(csv.data.0.contains(",unchanged,,\r\n"));
        assert!(!csv.data.0.contains("Unconfirmed"));
    }

    #[test]
    fn comparison_saved_bytes_match_preview_and_require_new_local_file() {
        let dir = std::env::temp_dir().join(format!(
            "unlatch-compare-{}-{}",
            std::process::id(),
            super::super::now()
        ));
        std::fs::create_dir(&dir).unwrap();
        for format in [Format::Csv, Format::Json] {
            let preview = fixture(1, true).preview(format, false).unwrap();
            let file = dir.join(format!("comparison.{}", format.ext()));
            assert!(preview.save(&dir.join("report.exe")).is_err());
            assert!(
                preview
                    .save(&dir.join(format!("report.dat:stream.{}", format.ext())))
                    .is_err()
            );
            preview.save(&file).unwrap();
            assert!(
                fixture(1, true)
                    .preview(format, true)
                    .unwrap()
                    .save(&file)
                    .is_err()
            );
            assert_eq!(std::fs::read_to_string(&file).unwrap(), preview.data.0);
            std::fs::remove_file(file).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
