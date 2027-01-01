use super::*;

#[test]
fn queue_import_preview_guards_working_selection_and_marks_versions() {
    let mut h = Harness::new();
    let mut first = h.app.catalog.apps[0].clone();
    first.name = "Twin".into();
    first.publisher = "Blue".into();
    first.version = "1.0".into();
    first.location = r"C:\Applications\Twin".into();
    let second = Program {
        id: "user".into(),
        per_user: true,
        publisher: "Orange".into(),
        ..first.clone()
    };
    h.app.set_apps(&h.ctx, vec![first.clone(), second.clone()]);
    h.app.flow.selecting = true;
    h.app.flow.selected = vec![first.clone()];
    h.click_label("Save queue");
    h.app.flow.selected = vec![second.clone()];
    first.version = "2.0".into();
    h.app.set_apps(&h.ctx, vec![first.clone(), second.clone()]);
    h.click_label("Load saved queue");
    assert!(h.label("Version changed · 1.0 → 2.0").is_some());
    assert!(h.label("Blue  ·  2.0  ·  System-wide").is_some());
    h.click_label("Cancel");
    assert_eq!(
        h.app.flow.selected.as_slice(),
        std::slice::from_ref(&second)
    );
    h.click_label("Load saved queue");
    h.click_label("Merge");
    assert_eq!(h.app.flow.selected, [second, first.clone()]);
    h.click_label("Load saved queue");
    h.click_label("Replace");
    assert_eq!(h.app.flow.selected, [first]);
    h.click_label("Forget saved queue");
    h.key(egui::Key::Escape);
    assert!(h.label("Load saved queue").is_some());
    h.click_label("Forget saved queue");
    h.click_label("Confirm");
    assert!(h.label("Load saved queue").is_none());
    assert_eq!(h.app.flow.selected.len(), 1);
    assert!(h.app.task.is_none() && !h.app.flow.running);
}

#[test]
fn missing_saved_apps_cannot_erase_the_existing_selection() {
    let mut h = Harness::new();
    h.app.flow.selecting = true;
    h.app.flow.selected = h.app.catalog.apps.clone();
    h.click_label("Save queue");
    let current = Program {
        id: "other".into(),
        name: "Replacement".into(),
        ..Default::default()
    };
    h.app.set_apps(&h.ctx, vec![current.clone()]);
    h.app.flow.selected = vec![current.clone()];
    h.click_label("Load saved queue");
    assert!(h.label("Missing, changed or protected").is_some());
    h.click_label("Replace");
    assert!(matches!(h.app.dialog, Some(Dialog::BatchPlan(_))));
    h.click_label("Cancel");
    assert_eq!(h.app.flow.selected, [current]);
}

#[test]
fn resume_rebuilds_visible_skipped_apps_with_fresh_commands_without_launching() {
    let mut h = Harness::new();
    let a = h.app.catalog.apps[0].clone();
    let mut b = Program {
        id: "second".into(),
        name: "Delta".into(),
        version: "3".into(),
        ..a.clone()
    };
    let c = Program {
        id: "third".into(),
        name: "Echo".into(),
        ..a.clone()
    };
    h.app.flow.selected = vec![a.clone(), b.clone(), c.clone()];
    h.app.flow.begin().unwrap();
    h.app.launch_blocked("Unavailable".into());
    h.app.flow.selected.clear();
    b.version = "4".into();
    b.command.push_str(" /updated");
    h.app.set_apps(&h.ctx, vec![a, b.clone(), c]);
    h.click_label("Search by app, publisher or ID");
    h.frame(vec![Event::Text("delta".into())]);
    h.click_label("Resume skipped apps");
    assert!(h.label("Version changed · 3 → 4").is_some());
    assert!(!h.app.flow.running && h.app.flow.selected.is_empty());
    h.click_label("Use this queue");
    assert!(h.app.page == Page::Installed && h.app.flow.selecting);
    assert_eq!(h.app.flow.selected, [b]);
    assert!(!h.app.flow.running && !h.app.flow.quiet && h.app.task.is_none());
    assert!(h.app.flow.pending.is_empty());
}

fn deliver_launch(h: &mut Harness, outcome: Result<Done, String>) {
    let (tx, result) = mpsc::channel();
    h.app.task = Some(Task {
        kind: TaskKind::Other,
        result,
        label: "Uninstall",
        wait: Some((Arc::new(AtomicBool::new(false)), Instant::now())),
        writing: false,
        close_requested: false,
    });
    assert!(tx.send(outcome).is_ok());
    h.app.receive(&h.ctx);
}

#[test]
fn rejected_launch_undoes_only_its_checkpoint_and_discards_guided_estimate() {
    let mut h = Harness::new();
    let p = h.app.catalog.apps[0].clone();
    let mut old = p.clone();
    old.name = "Old name".into();
    h.app.before_launch(&old).unwrap();
    deliver_launch(&mut h, Err("Unable to determine exit status".into()));
    let previous = h.app.flow.pending.clone();
    assert_eq!(
        previous.len(),
        1,
        "an uncertain outcome still needs recovery"
    );
    h.app.dialog = None;
    h.app.deep.test_preview(&p);
    h.app.page = Page::Deep;
    h.click_label("Review uninstaller");
    h.app.dialog = None;
    h.app.before_launch(&p).unwrap();
    assert!(h.app.baseline.is_some());
    assert_ne!(h.app.flow.pending, previous);
    deliver_launch(
        &mut h,
        Ok(Done::LaunchRejected("Registration changed".into())),
    );
    assert_eq!(h.app.flow.pending, previous);
    assert!(h.app.baseline.is_none());
    assert!(matches!(h.app.dialog, Some(Dialog::Error(_))));
}

#[test]
fn reusing_a_registration_keeps_each_pending_scan_independent() {
    for rename in [false, true] {
        let mut h = Harness::new();
        let old = h.app.catalog.apps[0].clone();
        let mut new = old.clone();
        if rename {
            new.name = "Replacement".into();
        } else {
            new.publisher = "New publisher".into();
        }
        h.app.before_launch(&old).unwrap();
        deliver_launch(&mut h, Err("Unknown status".into()));
        h.app.dialog = None;
        h.app.before_launch(&new).unwrap();
        assert_eq!(h.app.flow.pending.len(), 2);
        assert!(!h.app.flow.pending[0].matches(&old));
        assert!(h.app.flow.pending[0].matches(&new));
        let report = Report {
            app: new,
            found: vec![],
            registry: vec![],
            warnings: vec![],
            blocked: None,
        };
        deliver_launch(
            &mut h,
            Ok(Done::Scanned(
                Box::new(report),
                Some((vec![], vec![])),
                None,
            )),
        );
        assert_eq!(h.app.flow.pending.len(), 1);
        assert!(h.app.flow.pending[0].matches(&old));
        h.app.before_launch(&old).unwrap();
        assert_eq!(h.app.flow.pending.len(), 1, "repeat launches deduplicate");
    }
}

#[test]
fn invalid_command_leaves_no_new_checkpoint() {
    let mut h = Harness::new();
    let mut p = h.app.catalog.apps[0].clone();
    p.command.clear();
    h.app.before_launch(&p).unwrap();
    let result = Job::Uninstall(p).run(&AtomicBool::new(false));
    assert!(matches!(result, Ok(Done::LaunchRejected(_))));
    deliver_launch(&mut h, result);
    assert!(h.app.flow.pending.is_empty());
}

#[test]
fn escape_cancels_the_guided_estimate() {
    let mut h = Harness::new();
    h.app.deep.test_preview(&h.app.catalog.apps[0]);
    h.app.page = Page::Deep;
    h.click_label("Review uninstaller");
    h.key(egui::Key::Escape);
    assert!(h.app.dialog.is_none() && h.app.baseline.is_none());
}

#[test]
fn deep_move_invalidates_ordinary_scan_and_clears_selection() {
    let mut h = Harness::new();
    h.app.scan = Some(Report {
        app: h.app.catalog.apps[0].clone(),
        found: vec![cleanup::sample_finding()],
        registry: vec![],
        warnings: vec![],
        blocked: None,
    });
    h.app.selected = vec![true];
    h.app.page = Page::Deep;
    h.app.deep.test_completed_move();
    h.frame(vec![]);
    assert!(h.app.scan_stale && !h.app.deep.is_busy());
    assert_eq!(h.app.selected, [false]);
    h.app.page = Page::Leftovers;
    assert!(h.label("Cleanup report").is_none());
}

#[test]
fn changing_folder_mode_clears_selections_and_protects_hinted_caches() {
    let mut h = Harness::new();
    h.app.page = Page::Leftovers;
    let mut folder = cleanup::sample_finding();
    let mut clean = folder.clone();
    clean.path.push("Cache");
    clean.preview = Default::default();
    let mut hinted = folder.clone();
    hinted.path.push("GPUCache");
    folder.caches = vec![clean, hinted];
    h.app.scan = Some(Report {
        app: h.app.catalog.apps[0].clone(),
        found: vec![folder],
        registry: vec![],
        warnings: vec![],
        blocked: None,
    });
    h.app.selected = vec![true, true, true];
    h.frame(vec![]);
    assert_eq!(h.app.selected, [false, true, false]);
    h.click_label("Keep my data");
    assert_eq!(h.app.folder_mode, cleanup::FolderMode::Whole);
    assert_eq!(h.app.selected, [false]);
    h.app.selected = vec![true];
    h.click_label("Keep my data");
    assert_eq!(h.app.selected, [false, false, false]);
    assert!(h.app.task.is_none() && h.app.dialog.is_none());
}

#[test]
fn batch_completion_opens_grouped_review_with_no_selection() {
    let mut h = Harness::new();
    let app = h.app.catalog.apps[0].clone();
    h.app.flow.selected = vec![app.clone()];
    h.app.flow.begin().unwrap();
    h.app.before_launch(&app).unwrap();
    h.app.selected = vec![true];
    h.app.folder_mode = cleanup::FolderMode::Whole;
    let report = Report {
        app,
        found: vec![cleanup::sample_finding()],
        registry: vec![registry::example().item],
        warnings: vec!["Skipped one shared folder.".into()],
        blocked: None,
    };
    deliver_launch(
        &mut h,
        Ok(Done::Scanned(
            Box::new(report),
            Some((vec![], vec![])),
            None,
        )),
    );
    assert!(matches!(h.app.dialog, Some(Dialog::BatchResults)));
    assert!(h.label("Completed").is_some());
    assert!(h.label("Scan and review").is_some());
    assert!(h.label("Warnings (1)").is_some());
    assert!(!h.app.flow.running && h.app.task.is_none());
    assert_eq!(h.app.selected, [false]);
    assert_eq!(h.app.folder_mode, cleanup::FolderMode::KeepData);
    h.click_label("Close");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    assert!(h.app.page == Page::Leftovers);
    h.click_label("View batch results");
    assert!(matches!(h.app.dialog, Some(Dialog::BatchResults)));
    h.key(egui::Key::Escape);
    h.app.page = Page::Installed;
    h.click_label("View batch results");
    assert!(h.label("Batch cleanup review").is_some());
    assert_eq!(h.app.flow.pending.len(), 1);
    assert!(h.app.task.is_none());
    h.click_label("Forget batch results");
    h.click_label("Cancel");
    assert!(h.label("Scan and review").is_some());
    h.click_label("Forget batch results");
    h.click_label("Confirm");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    assert!(h.label("View batch results").is_none());
    assert_eq!(h.app.flow.pending.len(), 1);
}

#[test]
fn batch_wait_failure_keeps_the_pending_scan_and_never_retries_the_launch() {
    let mut h = Harness::new();
    let p = h.app.catalog.apps[0].clone();
    h.app.scan = Some(Report::paused(p.clone(), "Old result".into()));
    h.app.selected = vec![true];
    h.app.folder_mode = cleanup::FolderMode::Whole;
    h.app.flow.selected = vec![p.clone()];
    h.app.flow.begin().unwrap();
    h.app.before_launch(&p).unwrap();
    deliver_launch(&mut h, Err("Lost the process handle.".into()));
    assert_eq!(h.app.flow.pending.len(), 1);
    assert!(h.app.selected.is_empty() && h.app.scan_stale);
    assert_eq!(h.app.folder_mode, cleanup::FolderMode::KeepData);
    assert!(h.label("Review required").is_some());
    assert!(h.label("Lost the process handle.").is_some());
    assert!(h.label("Scan and review").is_some());
    assert!(h.app.task.is_none() && !h.app.flow.running);
}

#[test]
fn batch_failure_shows_failed_and_skipped_without_another_launch() {
    for preflight in [true, false] {
        let mut h = Harness::new();
        let a = h.app.catalog.apps[0].clone();
        let b = Program {
            id: "second".into(),
            name: "Second".into(),
            ..a.clone()
        };
        h.app.flow.selected = vec![a.clone(), b];
        h.app.flow.begin().unwrap();
        if preflight {
            h.app.launch_blocked("Blocked launch".into());
        } else {
            h.app.before_launch(&a).unwrap();
            deliver_launch(&mut h, Ok(Done::LaunchRejected("Blocked launch".into())));
        }
        assert!(matches!(h.app.dialog, Some(Dialog::BatchResults)));
        assert!(h.label("Failed").is_some());
        assert!(h.label("Blocked launch").is_some());
        assert!(h.label("Skipped").is_some());
        assert!(h.label("Scan and review").is_none());
        assert!(h.app.flow.pending.is_empty() && h.app.task.is_none());
        assert!(!h.app.flow.running && h.app.flow.selected.len() == 2);
    }
}

#[test]
fn batch_filters_search_without_replaying_or_forgetting_a_hidden_app() {
    let mut h = Harness::new();
    h.screen = Rect::from_min_size(Pos2::ZERO, vec2(830., 440.));
    let a = h.app.catalog.apps[0].clone();
    let b = Program {
        id: "second-id".into(),
        name: "Other tool".into(),
        publisher: "Málaga".into(),
        ..a.clone()
    };
    h.app.flow.selected = vec![a, b];
    h.app.flow.begin().unwrap();
    h.app.launch_blocked("Blocked launch".into());
    h.click_label("Issues (1)");
    assert!(h.label("Blocked launch").is_some());
    assert!(h.label("Other tool").is_none());
    h.click_label("Skipped (1)");
    assert!(h.label("Other tool").is_some());
    assert!(h.label("Blocked launch").is_none());
    h.click_label("Search by app, publisher or ID");
    h.frame(vec![Event::Text("  MÁLAGA ".into())]);
    assert!(h.label("All apps (1)").is_some());
    assert!(h.label("Other tool").is_some());
    h.click_label("Forget batch results");
    assert!(
        h.label("Forget all results, including hidden apps?")
            .is_some()
    );
    assert!(h.screen.shrink(12.).contains(h.label("Cancel").unwrap()));
    h.click_label("Issues (0)");
    assert!(h.label("Confirm").is_none());
    assert!(h.label("No matches in the available entries.").is_some());
    h.click_label("Clear");
    assert!(h.label("All apps (2)").is_some());
    assert!(h.label("Blocked launch").is_some());
    assert!(h.label("Other tool").is_some());
    assert!(h.app.task.is_none() && !h.app.flow.running);
    assert_eq!(h.app.flow.selected.len(), 2);
}
