//! Stopped timelines export from oldest to newest. Use a fixed event vocabulary
//! for private previews. Dynamic text may include paths, names or error details.
use super::*;
use crate::cli;
use serde::Serialize;
use std::fmt::Write;

#[derive(Serialize)]
struct Event<'a> {
    elapsed_s: u64,
    kind: &'static str,
    after_gap: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<&'a str>,
}

#[derive(Serialize)]
struct Report<'a> {
    names_redacted: bool,
    missed_or_partial_readings: u64,
    dropped_events: u64,
    folder: &'static str,
    registry: &'static str,
    subscriptions: usize,
    apps: &'static str,
    events: Vec<Event<'a>>,
}

impl<'a> Report<'a> {
    fn from_rows(rows: &'a VecDeque<(u64, String)>, coverage: Coverage, names: bool) -> Self {
        let events = rows
            .iter()
            .map(|(elapsed_s, line)| {
                let after_gap = line.starts_with("After gap · ");
                let text = line.strip_prefix("After gap · ").unwrap_or(line);
                let kind = [
                    "Created",
                    "Removed",
                    "Modified",
                    "Renamed from",
                    "Renamed to",
                    "Changed",
                    "Added",
                    "Registry activity",
                ]
                .into_iter()
                .find(|kind| {
                    text.strip_prefix(kind)
                        .is_some_and(|suffix| suffix.starts_with("   "))
                })
                .unwrap_or("Status");
                Event {
                    elapsed_s: *elapsed_s,
                    kind,
                    after_gap,
                    details: names.then_some(line.as_str()),
                }
            })
            .collect();
        Self {
            names_redacted: !names,
            missed_or_partial_readings: coverage.gaps,
            dropped_events: coverage.dropped,
            folder: coverage.folder.label(),
            registry: coverage.registry.label(),
            subscriptions: coverage.subscriptions,
            apps: coverage.apps.label(),
            events,
        }
    }
    fn render(&self, format: Format) -> Result<String, String> {
        if matches!(format, Format::Json) {
            return serde_json::to_string_pretty(self).map_err(|e| e.to_string());
        }
        let mut csv = String::from(
            "\u{feff}names_redacted,missed_or_partial_readings,dropped_events,folder,registry,subscriptions,apps,elapsed_s,kind,after_gap,details\r\n",
        );
        let prefix = format!(
            "{},{},{},{},{},{},{}",
            self.names_redacted,
            self.missed_or_partial_readings,
            self.dropped_events,
            self.folder,
            self.registry,
            self.subscriptions,
            self.apps
        );
        if self.events.is_empty() {
            write!(csv, "{prefix},,,,\r\n").unwrap();
        }
        for event in &self.events {
            write!(
                csv,
                "{prefix},{},{},{},{}\r\n",
                event.elapsed_s,
                event.kind,
                event.after_gap,
                cli::cell(event.details.unwrap_or_default())
            )
            .unwrap();
        }
        Ok(csv)
    }
}

impl Session {
    pub(crate) fn preview(&self, format: Format, names: bool) -> Result<Preview, String> {
        if self.running() || self.started.is_none() {
            return Err("Stop the recording before exporting its timeline.".into());
        }
        let rows = self.rows.lock().map_err(|_| "Timeline unavailable.")?;
        let coverage = *self
            .coverage
            .lock()
            .map_err(|_| "Recording summary unavailable.")?;
        let report = Report::from_rows(&rows, coverage, names);
        Ok(Preview::new(format, names, true, report.render(format)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_exports_are_redacted_and_disclose_gaps_even_without_events() {
        let coverage = Coverage {
            gaps: 2,
            dropped: 17,
            ..Default::default()
        };
        let rows = VecDeque::from([
            (0, "Folder watch stopped. C:\\Private".to_owned()),
            (7, "After gap · Added   Private".to_owned()),
            (9, "=Private,\"data\"".to_owned()),
        ]);
        let report = Report::from_rows(&rows, coverage, false);
        for format in [Format::Csv, Format::Json] {
            let redacted = report.render(format).unwrap();
            assert!(!redacted.contains("Private"));
            let with_names = Report::from_rows(&rows, coverage, true)
                .render(format)
                .unwrap();
            assert!(with_names.contains("Private"));
        }
        assert!(
            Report::from_rows(&rows, coverage, true)
                .render(Format::Csv)
                .unwrap()
                .contains("\"'=Private,\"\"data\"\"\"")
        );
        let data: serde_json::Value =
            serde_json::from_str(&report.render(Format::Json).unwrap()).unwrap();
        assert_eq!(data["missed_or_partial_readings"], 2);
        assert_eq!(data["dropped_events"], 17);
        assert_eq!(data["events"][1]["elapsed_s"], 7);
        assert_eq!(data["events"][1]["kind"], "Added");
        assert_eq!(data["events"][1]["after_gap"], true);
        assert!(data["events"][1].get("details").is_none());
        let empty = Report::from_rows(&VecDeque::new(), coverage, false)
            .render(Format::Csv)
            .unwrap();
        assert!(empty.contains("true,2,17,"));
    }

    #[test]
    fn timeline_must_be_stopped_before_preview() {
        let mut session = Session::default();
        assert!(session.preview(Format::Csv, false).is_err());
        session.started = Some(Instant::now());
        session.stop = Some(Arc::new(AtomicBool::new(false)));
        assert!(session.preview(Format::Csv, false).is_err());
        session.end();
        let preview = session.preview(Format::Csv, false).unwrap();
        assert!(preview.timeline && !preview.names);
    }
}
