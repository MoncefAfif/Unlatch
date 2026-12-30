use super::*;

fn deliver_launch(h: &mut Harness, outcome: Result<Done, String>) {
    let (tx, result) = mpsc::channel();
    h.app.task = Some(Task {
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
