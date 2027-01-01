use super::*;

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
