//! Localize only known interface copy. Paths, registry values, app names,
//! third-party text, and diagnostic payloads remain exactly as received.
use serde::{Deserialize, Serialize};
use std::cell::Cell;

mod batch;
mod guided;
mod messages;
mod recovery;
mod references;
mod session;
mod storage;
mod upgrade;
mod western;

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    French,
    Arabic,
    Spanish,
    German,
}

thread_local! {
    static ACTIVE: Cell<Language> = const {Cell::new(Language::English)};
}
pub fn select(language: Language) {
    ACTIVE.set(language);
}

pub fn tr(text: &str) -> String {
    // Leave the Windows error detail in its original order, even for Arabic.
    if let Some(detail) = text.strip_prefix("Could not clear the pending scan. ") {
        return format!("{} {detail}", tr("Could not clear the pending scan."));
    }
    match ACTIVE.get() {
        Language::English => text.to_owned(),
        Language::Arabic => {
            localized(text, Language::Arabic).map_or_else(|| text.to_owned(), |s| arabic(&s))
        }
        language => localized(text, language).unwrap_or_else(|| text.to_owned()),
    }
}

// Search in logical text order before Arabic glyph shaping and bidi layout.
pub(crate) fn matches_label(key: &str, lower_query: &str) -> bool {
    lower_query.is_empty()
        || key.to_lowercase().contains(lower_query)
        || localized(key, ACTIVE.get()).is_some_and(|s| s.to_lowercase().contains(lower_query))
}

// Translate labels that contain numbers without interpreting any app data as
// formatting directives. Unknown messages pass through unchanged.
fn localized(text: &str, language: Language) -> Option<String> {
    let rtl = language == Language::Arabic;
    let lookup = |s: &str| {
        let base = match language {
            Language::English => return None,
            Language::Arabic | Language::French => {
                messages::message(s).map(|(fr, ar)| if rtl { ar } else { fr })
            }
            Language::Spanish | Language::German => western::message(s).map(|(es, de)| {
                if language == Language::Spanish {
                    es
                } else {
                    de
                }
            }),
        };
        base.or_else(|| upgrade::message(s, language))
            .or_else(|| guided::message(s, language))
            .or_else(|| recovery::message(s, language))
            .or_else(|| references::message(s, language))
            .or_else(|| storage::message(s, language))
            .or_else(|| batch::message(s, language))
            .or_else(|| session::message(s, language))
    };
    if let Some(s) = lookup(text) {
        return Some(s.to_owned());
    }
    if let Some((key, count)) = text.split_once("  ·  ")
        && count.trim().parse::<usize>().is_ok()
        && let Some(s) = lookup(key)
    {
        return Some(format!("{s}  ·  {}", count.trim()));
    }
    if let Some((key, count)) = text.split_once(" (")
        && let Some(n) = count.strip_suffix(')')
        && n.parse::<usize>().is_ok()
        && let Some(s) = lookup(key)
    {
        return Some(format!("{s} ({n})"));
    }
    for suffix in ["min ago", "h ago", "d ago"] {
        if let Some(number) = text.strip_suffix(suffix)
            && let Ok(n) = number.trim().parse::<u64>()
            && let Some(label) = lookup(suffix)
        {
            return Some(label.replace("{}", &n.to_string()));
        }
    }
    for (marker, unit) in [("    ·    Moved ", "Moved"), ("    ·    Saved ", "Saved")] {
        if let Some((before, age)) = text.rsplit_once(marker)
            && !age.contains('·')
            && let Some(value) = localized(age, language)
            && let Some(label) = lookup(unit)
        {
            let summary = if numbers("{} subkeys    ·    {} values", before).is_some() {
                localized(before, language)?
            } else if rtl {
                format!("\u{200e}{before}")
            } else {
                before.to_owned()
            };
            return Some(format!("{summary}    ·    {label} {value}"));
        }
    }
    for template in [
        "Moved {} folder(s) to Recovery.",
        "Permanently deleted {} of quarantined files.",
        "Uninstaller exited with code {}. Check the program before cleaning up.",
        "Delete all files in this quarantine copy ({}). This skips the Recycle Bin.",
        "{} subkeys    ·    {} values",
        "Queue paused at {} of {}. Review the remaining apps before continuing.",
        "{} of {} uninstallers finished. Review the remaining scans individually.",
    ] {
        if let Some(values) = numbers(template, text)
            && let Some(msg) = lookup(template)
        {
            let mut result = msg.to_owned();
            for value in values.into_iter().flatten() {
                // A leading LRM keeps a decimal size and its Latin unit
                // together, e.g. "2.4 MB" in a right-to-left warning.
                if rtl && value.contains(' ') {
                    result = result.replacen("{}", &format!("\u{200e}{value}"), 1);
                } else {
                    result = result.replacen("{}", value, 1);
                }
            }
            return Some(result);
        }
    }
    None
}

// A known phrase may contain one or two counts or a human-readable size.
fn numbers<'a>(template: &str, text: &'a str) -> Option<[Option<&'a str>; 2]> {
    let (prefix, tail) = template.split_once("{}")?;
    let rest = text.strip_prefix(prefix)?;
    if let Some((middle, suffix)) = tail.split_once("{}") {
        let (first, second) = rest.strip_suffix(suffix)?.split_once(middle)?;
        first.parse::<u64>().ok()?;
        second.parse::<u64>().ok()?;
        return Some([Some(first), Some(second)]);
    }
    let value = rest.strip_suffix(tail)?;
    if let Some((n, unit)) = value.split_once(' ') {
        if !matches!(unit, "B" | "KB" | "MB" | "GB" | "TB" | "PB" | "EB")
            || !n.parse::<f64>().ok()?.is_finite()
        {
            return None;
        }
    } else {
        value.parse::<u64>().ok()?;
    }
    Some([Some(value), None])
}

// egui 0.31 lays out glyphs in visual order. Resolve each wrapped Arabic
// paragraph one line at a time so a multi-line notice reads top to bottom.
pub fn paragraph(ui: &egui::Ui, text: &str) -> String {
    if ACTIVE.get() != Language::Arabic {
        return tr(text);
    }
    let Some(source) = localized(text, Language::Arabic) else {
        return text.to_owned();
    };
    let max = ui.available_width().max(70.) - 4.;
    let mut out = Vec::new();
    for para in source.lines() {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let segment = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            let width = ui
                .painter()
                .layout_no_wrap(
                    arabic(&segment),
                    egui::FontId::proportional(14.),
                    egui::Color32::WHITE,
                )
                .size()
                .x;
            if !line.is_empty() && width > max {
                out.push(arabic(&line));
                line = word.to_owned();
            } else {
                line = segment;
            }
        }
        out.push(arabic(&line));
    }
    out.join("\n")
}

// Contextual glyphs from Unicode Arabic Presentation Forms B. Offsets
// within each run are isolated, final, initial, medial. The bundled
// dictionary uses Arabic without vocalization marks. This is display-only.
fn forms(c: char) -> Option<(u32, u32)> {
    match c {
        'ء' => Some((0xfe80, 1)),
        'آ' => Some((0xfe81, 2)),
        'أ' => Some((0xfe83, 2)),
        'ؤ' => Some((0xfe85, 2)),
        'إ' => Some((0xfe87, 2)),
        'ئ' => Some((0xfe89, 4)),
        'ا' => Some((0xfe8d, 2)),
        'ب' => Some((0xfe8f, 4)),
        'ة' => Some((0xfe93, 2)),
        'ت'..='خ' => Some((0xfe95 + (c as u32 - 'ت' as u32) * 4, 4)),
        'د'..='ز' => Some((0xfea9 + (c as u32 - 'د' as u32) * 2, 2)),
        'س'..='غ' => Some((0xfeb1 + (c as u32 - 'س' as u32) * 4, 4)),
        'ف'..='ه' => Some((0xfed1 + (c as u32 - 'ف' as u32) * 4, 4)),
        'و' => Some((0xfeed, 2)),
        'ى' => Some((0xfeef, 2)),
        'ي' => Some((0xfef1, 4)),
        '\u{fef5}' | '\u{fef7}' | '\u{fef9}' | '\u{fefb}' => Some((c as u32, 2)),
        _ => None,
    }
}

pub fn arabic(line: &str) -> String {
    // Combine lam-alef before determining neighboring joining forms.
    let source = line
        .replace("لآ", "\u{fef5}")
        .replace("لأ", "\u{fef7}")
        .replace("لإ", "\u{fef9}")
        .replace("لا", "\u{fefb}");
    let mut glyphs = String::new();
    let mut iter = source.chars().peekable();
    let mut previous = false;
    while let Some(c) = iter.next() {
        if let Some((base, len)) = forms(c) {
            let prev = previous && len >= 2;
            let next = len == 4
                && iter
                    .peek()
                    .and_then(|n| forms(*n))
                    .is_some_and(|(_, size)| size >= 2);
            let pos = (prev as u32) + 2 * (next as u32);
            glyphs.push(char::from_u32(base + pos).unwrap_or(c));
            previous = len == 4;
        } else {
            glyphs.push(c);
            previous = false;
        }
    }
    let info = unicode_bidi::BidiInfo::new(&glyphs, Some(unicode_bidi::Level::rtl()));
    let mut output = String::new();
    for para in &info.paragraphs {
        for c in info.reorder_line(para, para.range.clone()).chars() {
            output.push(match c {
                '\u{200e}' => continue,
                '(' => ')',
                ')' => '(',
                '[' => ']',
                ']' => '[',
                _ => c,
            });
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guided_and_recovery_labels_cover_all_display_languages() {
        for lang in [
            Language::Spanish,
            Language::German,
            Language::French,
            Language::Arabic,
        ] {
            select(lang);
            for key in [
                "Verify backups",
                "Verifying backups…",
                "Metadata checked",
                "SHA-256 verified",
                "No saved checksum",
                "Registry backups verified",
                "Warnings",
                "Changing the search clears hidden selections.",
                "Guided uninstall",
                "Review uninstaller",
                "Review leftovers",
                "Cleanup report",
                "Copy report",
                "Save report",
                "Open Recovery",
                "Add exclusion",
                "Remove exclusion",
                "Permanent exclusions",
                "Protected by your settings",
                "Protect key",
                "Always protect folder",
                "Protected by exclusion",
                "Report a bug",
                "Open Discord",
                "Steps to reproduce",
                "Expected result",
                "Actual result",
                "Copy and open GitHub",
                "Start guided uninstall",
                "Scan complete",
                "Review required",
                "Back to results",
                "Cleanup summary",
                "Cleanup history",
                "Matched folders",
                "Registry matches",
                "Next steps",
                "Recovery and report",
                "Starting",
                "Ready",
                "Polling only",
                "Unavailable",
                "Stop recording, check the folder and try again.",
                "Could not clear the pending scan.",
                "File events incomplete. Take a fresh snapshot.",
                "Registry",
                "Folder",
                "Installed apps",
                "Incomplete",
            ] {
                let label = tr(key);
                assert!(!label.trim().is_empty());
                assert_ne!(label, key, "{lang:?} — {key}");
            }
            assert!(tr("Permanent exclusions (3)").contains("(3)"));
            assert!(tr("Could not clear the pending scan. Code 42").ends_with("Code 42"));
        }
        select(Language::English);
    }

    #[test]
    fn all_languages_cover_navigation_and_destructive_confirmations() {
        for lang in [
            Language::Spanish,
            Language::German,
            Language::French,
            Language::Arabic,
        ] {
            select(lang);
            assert_eq!(
                serde_json::from_str::<Language>(&serde_json::to_string(&lang).unwrap()).unwrap(),
                lang
            );
            for key in [
                "Installed apps",
                "Leftover scan",
                "Deep scan",
                "Recovery",
                "History",
                "Disk usage",
                "Windows tools",
                "Explore",
                "Install monitor",
                "Settings",
                "Find a command",
                "Save queue",
                "Quiet MSI removal without restart",
                "Start recording",
                "Keep my data",
                "Review forced removal",
                "Delete permanently",
                "Back up and remove",
                "Restore key",
                "I reviewed this folder and want to move all its contents.",
                "This moves the entire folder into Recovery. No space is freed until you permanently delete that copy.",
                "I understand this cannot be undone.",
                "Unsigned builds require manual installation.",
            ] {
                assert_ne!(tr(key), key, "{lang:?}: {key}");
            }
        }
        select(Language::English);
    }

    #[test]
    fn western_translations_cover_original_dictionary_and_preserve_slots() {
        for line in include_str!("i18n/messages.rs").lines() {
            let Some((literal, _)) = line.trim_start().split_once(" => (") else {
                continue;
            };
            let key: String = serde_json::from_str(literal).unwrap();
            let (es, de) = western::message(&key).unwrap_or_else(|| panic!("Missing {key}"));
            // Relative time keys are suffixes. The localized templates also
            // place the numeric amount, which is outside the English key.
            let slots = match key.as_str() {
                "min ago" | "h ago" | "d ago" => 1,
                _ => key.matches("{}").count(),
            };
            for label in [es, de] {
                assert!(!label.trim().is_empty());
                assert_eq!(label.matches("{}").count(), slots, "{key}");
            }
        }
    }

    #[test]
    fn localized_actions_leave_paths_and_unrecognized_strings_untouched() {
        for lang in [
            Language::English,
            Language::French,
            Language::Arabic,
            Language::Spanish,
            Language::German,
        ] {
            select(lang);
            assert_eq!(tr(r"C:\Équipe\Settings\ملف"), r"C:\Équipe\Settings\ملف");
            assert_eq!(tr("Launcher 42"), "Launcher 42");
            if lang != Language::English {
                assert_ne!(tr("Uninstall"), "Uninstall");
                assert!(tr("Move to recovery (42)").contains("42"));
            }
        }
        select(Language::English);
    }
    #[test]
    fn arabic_joins_neighbors_and_preserves_latin_order() {
        assert_eq!(arabic("باب"), "\u{fe8f}\u{fe8e}\u{fe91}");
        assert_eq!(arabic("لا"), "\u{fefb}");
        assert_eq!(arabic("لالا"), "\u{fefb}\u{fefb}");
        assert!(arabic("تحديث Windows 11").contains("Windows 11"));
        assert!(arabic("حذف (123)").contains("(123)"));
    }
    #[test]
    fn localized_numeric_messages_preserve_the_amounts() {
        for lang in [
            Language::French,
            Language::Arabic,
            Language::Spanish,
            Language::German,
        ] {
            select(lang);
            for (msg, value) in [
                ("Moved 53 folder(s) to Recovery.", "53"),
                (
                    "Delete all files in this quarantine copy (2.4 MB). This skips the Recycle Bin.",
                    "2.4 MB",
                ),
                ("3 subkeys    ·    48 values", "48"),
                (
                    "Queue paused at 3 of 10. Review the remaining apps before continuing.",
                    "10",
                ),
                (
                    "3 of 17 uninstallers finished. Review the remaining scans individually.",
                    "17",
                ),
                ("2.4 MB    ·    Moved 19 h ago", "19"),
            ] {
                let result = tr(msg);
                assert_ne!(result, msg);
                assert!(result.contains(value), "{msg} → {result}, expected {value}");
                assert!(!result.contains("{}"));
            }
            let unknown = "Moved My App folder(s) to Recovery.";
            assert_eq!(tr(unknown), unknown);
        }
        select(Language::English);
    }
}
