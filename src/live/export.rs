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
    evidence: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<&'a str>,
}

#[derive(Serialize)]
struct Context<'a> {
    start_unix_s: u64,
    stop_unix_s: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_folder: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    registry_branch: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    app: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<&'a str>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    filtered_out: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording: Option<Context<'a>>,
    events: Vec<Event<'a>>,
}

impl<'a> Report<'a> {
    fn from_rows(
        rows: &'a VecDeque<(u64, String)>,
        coverage: Coverage,
        names: bool,
        filter: &Filter,
    ) -> Self {
        let events: Vec<_> = rows
            .iter()
            .filter(|(_, line)| filter.includes(line))
            .map(|(elapsed_s, line)| {
                let (kind, after_gap) = event_kind(line);
                Event {
                    elapsed_s: *elapsed_s,
                    kind,
                    after_gap,
                    evidence: None,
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
            filtered_out: filter.active().then_some(rows.len() - events.len()),
            recording: None,
            events,
        }
    }
    fn attach(&mut self, origin: &'a Origin, link: &'a recordings::Association) {
        let Some(stop) = origin.stop else { return };
        let detailed = !self.names_redacted;
        let linked = detailed && !link.name.trim().is_empty();
        self.recording = Some(Context {
            start_unix_s: origin.start,
            stop_unix_s: stop,
            local_folder: detailed.then_some(&origin.path),
            registry_branch: detailed.then_some(&origin.branch),
            app: linked.then_some(&link.name),
            version: linked.then_some(&link.version),
        });
        if linked {
            let name = link.folded_name();
            for event in &mut self.events {
                event.evidence = event.details.map(|line| recordings::hint(line, &name));
            }
        }
    }
    fn render(&self, format: Format) -> Result<String, String> {
        if matches!(format, Format::Json) {
            return serde_json::to_string_pretty(self).map_err(|e| e.to_string());
        }
        let mut csv = String::from(
            "\u{feff}names_redacted,missed_or_partial_readings,dropped_events,folder,registry,subscriptions,apps,",
        );
        let mut prefix = format!(
            "{},{},{},{},{},{},{}",
            self.names_redacted,
            self.missed_or_partial_readings,
            self.dropped_events,
            self.folder,
            self.registry,
            self.subscriptions,
            self.apps
        );
        if let Some(count) = self.filtered_out {
            csv.push_str("filtered_out,");
            write!(prefix, ",{count}").unwrap();
        }
        // Keep long target paths on the first row only, including for
        // exports with zero matches. All fields still use CSV escaping.
        let header = self.recording.as_ref().map(|r| {
            csv.push_str(
                "start_unix_s,stop_unix_s,local_folder,registry_branch,app,version,evidence,",
            );
            format!(
                "{},{},{},{},{},{}",
                r.start_unix_s,
                r.stop_unix_s,
                cli::cell(r.local_folder.unwrap_or_default()),
                cli::cell(r.registry_branch.unwrap_or_default()),
                cli::cell(r.app.unwrap_or_default()),
                cli::cell(r.version.unwrap_or_default())
            )
        });
        csv.push_str("elapsed_s,kind,after_gap,details\r\n");
        if self.events.is_empty() {
            csv.push_str(&prefix);
            if let Some(values) = &header {
                write!(csv, ",{values},").unwrap();
            }
            csv.push_str(",,,,\r\n");
        }
        for (index, event) in self.events.iter().enumerate() {
            csv.push_str(&prefix);
            if let Some(values) = &header {
                let targets = if index == 0 { values.as_str() } else { ",,,,," };
                write!(csv, ",{targets},{}", event.evidence.unwrap_or_default()).unwrap();
            }
            write!(
                csv,
                ",{},{},{},{}\r\n",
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
        let filter = Filter::new(self.scope, &self.filter);
        let mut report = Report::from_rows(&rows, coverage, names, &filter);
        if let Some(origin) = &self.origin {
            report.attach(origin, &self.library.binding);
        }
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
        let all = Filter::new(Scope::All, "");
        let report = Report::from_rows(&rows, coverage, false, &all);
        for format in [Format::Csv, Format::Json] {
            let redacted = report.render(format).unwrap();
            assert!(!redacted.contains("Private"));
            assert!(!redacted.contains("filtered_out"));
            let with_names = Report::from_rows(&rows, coverage, true, &all)
                .render(format)
                .unwrap();
            assert!(with_names.contains("Private"));
        }
        assert!(
            Report::from_rows(&rows, coverage, true, &all)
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
        let empty = Report::from_rows(&VecDeque::new(), coverage, false, &all)
            .render(Format::Csv)
            .unwrap();
        assert!(empty.contains("true,2,17,"));
    }

    #[test]
    fn filtered_timeline_preserves_coverage_without_revealing_hidden_events_or_query() {
        let coverage = Coverage {
            gaps: 2,
            dropped: 3,
            folder: Source::Incomplete,
            ..Default::default()
        };
        let rows = VecDeque::from([
            (0, "Watching folder and descendants".to_owned()),
            (1, r"Created   Demo Folder\Private.txt".to_owned()),
            (2, r"After gap · Added   Demo Folder\Private.txt".to_owned()),
            (3, "After gap · Added   Hidden".to_owned()),
        ]);
        let search = Filter::new(Scope::AfterGap, r#""DEMO Folder/" private"#);
        for names in [true, false] {
            let report = Report::from_rows(&rows, coverage, names, &search);
            assert_eq!(report.filtered_out, Some(3));
            assert_eq!(report.events.len(), 1);
            assert!(report.events[0].after_gap);
            assert_eq!(report.events[0].elapsed_s, 2);
            for format in [Format::Csv, Format::Json] {
                let text = report.render(format).unwrap();
                assert!(text.contains("filtered_out") && text.contains("Incomplete"));
                assert_eq!(text.contains("Private.txt"), names);
                assert!(
                    !text.contains("DEMO") && !text.contains("Hidden") && !text.contains("Created")
                );
            }
        }
        let empty = Report::from_rows(&rows, coverage, true, &Filter::new(Scope::All, "no-match"));
        assert!(empty.events.is_empty());
        let csv = empty.render(Format::Csv).unwrap();
        assert_eq!(csv.lines().count(), 2);
        assert!(csv.contains("false,2,3,Incomplete,Starting,0,Starting,4,,,,"));
        assert!(!csv.contains("no-match"));
    }

    #[test]
    fn event_filter_matches_localized_actions_but_never_classifies_words_inside_a_filename() {
        crate::i18n::select(crate::i18n::Language::French);
        let query = Filter::new(Scope::Changes, "créé ÉDITEUR");
        assert!(query.includes("Created   Éditeur"));
        assert!(!query.includes("Status   Created   Éditeur"));
        let status = Filter::new(Scope::Status, "");
        assert!(status.includes("Watching folder and descendants"));
        assert!(!status.includes("Removed   Status"));
        crate::i18n::select(crate::i18n::Language::English);
    }

    #[test]
    fn recording_exports_use_frozen_context_redact_paths_and_keep_gap_classification() {
        let mut origin = Origin::start(r"C:\SecretFolder", r"Software\SecretBranch");
        origin.start = 987654;
        origin.stop = Some(987660);
        let mut link = recordings::Association::default();
        link.name = "Secret App".into();
        link.version = "Secret version".into();
        let events = VecDeque::from([
            (2, "After gap · Changed   Secret App".into()),
            (3, "Created   Other".into()),
        ]);
        for detailed in [false, true] {
            let mut report = Report::from_rows(
                &events,
                Coverage::default(),
                detailed,
                &Filter::new(Scope::All, ""),
            );
            report.attach(&origin, &link);
            for format in [Format::Csv, Format::Json] {
                let text = report.render(format).unwrap();
                assert!(text.contains("987654") && text.contains("987660"));
                for field in [
                    "SecretFolder",
                    "SecretBranch",
                    "Secret App",
                    "Secret version",
                    "Unattributed",
                ] {
                    assert_eq!(text.contains(field), detailed, "{field}");
                }
                if matches!(format, Format::Csv) {
                    let widths: Vec<_> = text.lines().map(|s| s.split(',').count()).collect();
                    assert!(widths.windows(2).all(|pair| pair[0] == pair[1]));
                }
            }
            let mut report = Report::from_rows(
                &events,
                Coverage::default(),
                detailed,
                &Filter::new(Scope::AfterGap, ""),
            );
            report.attach(&origin, &link);
            let value: serde_json::Value =
                serde_json::from_str(&report.render(Format::Json).unwrap()).unwrap();
            assert_eq!(value["events"][0]["after_gap"], true);
            assert_eq!(value["filtered_out"], 1);
        }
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
