use super::*;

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
