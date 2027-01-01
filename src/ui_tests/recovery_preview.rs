use super::*;

#[test]
fn undo_latest_cleanup_previews_one_session_and_never_runs_on_click() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let mut recent = cleanup::sample_backup();
    recent.session = Some(123);
    let mut key = registry::example();
    key.session = Some(123);
    let mut old = recent.clone();
    old.id = "old".into();
    old.session = Some(17);
    old.created -= 90;
    old.original.push("Unrelated");
    let recent_path = recent.original.display().to_string();
    h.app.recovery_items = model::Recovery {
        folders: vec![old, recent],
        registry: vec![key],
        ..Default::default()
    };
    h.app.recovery_query = "Alpine".into();
    assert!(h.label("Undo last cleanup").is_none());
    h.app.recovery_query.clear();
    h.click_label("Undo last cleanup");
    h.app.dispatch_recovery_tool(&h.ctx);
    assert!(h.label("Check backups").is_some());
    assert!(h.label("Restore selected").is_none());
    // The unfiltered list remains visible behind the modal. Only the two
    // current entries belong in the dialog, never the older nested path.
    assert!(h.label("Alpine Studio   ·   2").is_some());
    assert!(h.label(&recent_path).is_some());
    assert!(h.label(r"HKCU\Software\Alpine Studio").is_some());
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}

#[test]
fn recovery_filters_follow_search_and_hide_irrelevant_actions() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    h.app.recovery_items = model::Recovery {
        folders: vec![cleanup::sample_backup()],
        registry: vec![registry::example()],
        ..Default::default()
    };
    h.click_label("Registry (1)");
    assert!(h.label("Restore key").is_some());
    assert!(h.label("Newest first").is_none());
    assert!(h.label("Restore folder").is_none());
    assert!(h.label("Delete permanently").is_none());
    h.click_label("Folders (1)");
    assert!(h.label("Restore key").is_none());
    assert!(h.label("Restore folder").is_some());
    h.app.recovery_query = "HKCU".into();
    assert!(h.label("Folders (0)").is_some());
    assert!(h.label("All backups (1)").is_some());
    assert!(h.label("Restore folder").is_none());
    h.click_label("All backups (1)");
    assert!(h.label("Restore key").is_some());
    assert!(h.app.task.is_none() && h.app.dialog.is_none());
}

#[test]
fn recovery_type_filter_invalidates_hidden_review_even_before_confirmation() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let backup = cleanup::sample_backup();
    let name = backup.original.display().to_string();
    h.app.recovery_items = model::Recovery {
        folders: vec![backup],
        registry: vec![registry::example()],
        ..Default::default()
    };
    h.click_label("Restore by app");
    h.click_label(&name);
    h.click_label("Review selection");
    h.app.dispatch_recovery_tool(&h.ctx);
    assert!(matches!(h.app.dialog, Some(Dialog::RestoreGroup)));
    h.app.recovery_tools.kind = recovery_tools::BackupKind::Registry;
    assert!(h.label("Restore selected").is_none());
    assert!(
        h.label("Invalid recovery selection. Review the backups again.")
            .is_some()
    );
    h.click_label("Cancel");
    h.click_label("All backups (2)");
    assert!(h.label("Review selection").is_none());
    assert!(h.app.task.is_none() && h.app.dialog.is_none());
}

#[test]
fn selective_recovery_previews_one_destination_and_cancel_writes_nothing() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let files = cleanup::FileIndex::sample();
    let target = files.destination(1).unwrap();
    h.deliver(
        false,
        Ok(Done::RecoveryTool(recovery_tools::Outcome::FileList(Ok(
            Box::new(files),
        )))),
    );
    assert!(h.label("Copy file").is_none());
    h.click_label(r"games\world.sav");
    assert!(h.label("Recover this file?").is_some());
    assert!(h.label(target.to_str().unwrap()).is_some());
    assert!(h.label("Copy file").is_some());
    assert!(h.app.task.is_none());
    h.click_label("Choose another file");
    assert!(h.label("Copy file").is_none());
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}

#[test]
fn selective_recovery_search_and_sort_keep_the_verified_file_and_size_in_sync() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let files = cleanup::FileIndex::sample();
    let target = files.destination(1).unwrap();
    h.deliver(
        false,
        Ok(Done::RecoveryTool(recovery_tools::Outcome::FileList(Ok(
            Box::new(files),
        )))),
    );
    let save = r"games\world.sav";
    let settings = r"settings\preferences.ini";
    assert!(h.label(save).unwrap().y < h.label(settings).unwrap().y);
    h.click_label("Largest first");
    assert!(h.label(save).unwrap().y > h.label(settings).unwrap().y);
    h.click_label("Search by filename or path");
    h.frame(vec![Event::Text(r#""GaMes/World.SAV""#.into())]);
    assert!(h.label("Files  ·  1 / 2  ·  128 B").is_some());
    assert!(h.label(settings).is_none());
    h.click_label(save);
    assert!(h.label(target.to_str().unwrap()).is_some());
    h.click_label("Choose another file");
    assert!(h.label(settings).is_none());
    h.click_label("Clear search");
    assert!(h.label(save).unwrap().y > h.label(settings).unwrap().y);
    h.click_label("By path");
    assert!(h.label(save).unwrap().y < h.label(settings).unwrap().y);
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}

#[test]
fn grouped_recovery_disables_overlap_until_the_conflict_is_cleared() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let backup = cleanup::sample_backup();
    let mut cache = backup.clone();
    cache.id = "cache copy".into();
    cache.created = cache.created.saturating_sub(5);
    cache.original.push("GPUCache");
    let root = backup.original.display().to_string();
    let nested = cache.original.display().to_string();
    h.app.recovery_items.folders = vec![backup, cache];
    h.click_label("Restore by app");
    h.click_label(&root);
    let message = "This destination overlaps a selected backup.";
    assert!(h.label(message).is_some());
    h.click_label(&nested);
    assert!(h.label(message).is_some());
    h.click_label("Review selection");
    // The harness draws the UI without running App's post-draw dispatch.
    h.app.dispatch_recovery_tool(&h.ctx);
    assert!(matches!(h.app.dialog, Some(Dialog::RestoreGroup)));
    h.click_label("Cancel");
    h.click_label("Clear selection");
    assert!(h.label(message).is_none());
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}

#[test]
fn restore_preview_shows_conflict_and_destination_before_any_move() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let backup = cleanup::sample_backup();
    let original = backup.original.display().to_string();
    let target = r"C:\Demo\Restored\test";
    let review = cleanup::RestorePreview {
        backup,
        files: recovery_tools::Preview::sample(),
        conflict: Some("The destination already exists. Nothing was overwritten.".into()),
        destination: target.into(),
    };
    h.deliver(
        false,
        Ok(Done::RecoveryTool(recovery_tools::Outcome::Previewed(Ok(
            Box::new(review),
        )))),
    );
    for label in [
        &original,
        "Original location unavailable.",
        target,
        "Restore to new folder",
    ] {
        assert!(h.label(label).is_some(), "{label}");
    }
    assert!(h.app.task.is_none());
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}
