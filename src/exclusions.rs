//! A protection applies both to a subtree and to operations on its ancestors.
use crate::{preferences::Prefs, style::*};
use std::path::Path;

const MAX: usize = 500;

// Explorer copies quoted paths. Registry Editor includes the local Computer
// prefix. Keep the strict parser for saved rules and internal cleanup targets.
fn pasted(input: &str) -> String {
    let text = input.trim();
    let text = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text);
    let name = text.replace('/', "\\").to_lowercase();
    if let Some(registry) = name.strip_prefix("computer\\")
        && (registry.starts_with("hkey_current_user\\")
            || registry.starts_with("hkey_local_machine\\"))
    {
        return registry.to_owned();
    }
    name
}
fn canonical(input: &str) -> Option<String> {
    let name = input.trim().replace('/', "\\").to_lowercase();
    let name = name.trim_end_matches('\\');
    if name.len() > 4096 || name.chars().any(|c| {
        c.is_control()
            || matches!(c,'*'|'?'|'<'|'>'|'"'|'|'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    }) {
        return None;
    }
    let (prefix, tail) = name.split_once('\\')?;
    let prefix = match prefix {
        "hkey_current_user" | "hkcu" => "hkcu",
        "hkey_local_machine" | "hklm" => "hklm",
        p if p.len() == 2 && p.as_bytes()[0].is_ascii_alphabetic() && p.ends_with(':') => p,
        _ => return None,
    };
    if tail
        .split('\\')
        .any(|part| part.is_empty() || part.ends_with([' ', '.']) || part.contains(':'))
    {
        return None;
    }
    // A user can paste a 32-bit registry path from Registry Editor.
    // Treat both registry views as protected, just like the in-app shortcut.
    if matches!(prefix, "hkcu" | "hklm") {
        if tail == r"software\wow6432node" {
            return Some(format!(r"{prefix}\software"));
        }
        if let Some(suffix) = tail.strip_prefix(r"software\wow6432node\") {
            if suffix.split('\\').next() == Some("wow6432node") {
                return None;
            }
            return Some(format!(r"{prefix}\software\{suffix}"));
        }
    }
    Some(format!("{prefix}\\{tail}"))
}

pub(crate) fn valid(saved: &str) -> bool {
    canonical(saved).as_deref() == Some(saved)
}

fn overlaps(a: &str, b: &str) -> bool {
    fn inside(a: &str, b: &str) -> bool {
        a.strip_prefix(b)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('\\'))
    }
    inside(a, b) || inside(b, a)
}
impl Prefs {
    pub(crate) fn excludes(&self, target: &str) -> bool {
        if self.failed {
            return true;
        }
        if self.exclusions.is_empty() {
            return false;
        }
        canonical(target)
            .is_none_or(|key| self.exclusions.iter().any(|saved| overlaps(saved, &key)))
    }
    pub(crate) fn excludes_path(&self, path: &Path) -> bool {
        path.to_str().is_none_or(|p| self.excludes(p))
    }
    pub(crate) fn protect_path(&mut self, input: &str) -> Result<bool, &'static str> {
        let key=canonical(input).ok_or("Enter a full local path or a registry key under HKCU or HKLM. Wildcards are unsupported.")?;
        if self.exclusions.contains(&key) {
            return Ok(false);
        }
        if self.exclusions.len() >= MAX {
            return Err("Remove an exclusion before adding another.");
        }
        Ok(self.exclusions.insert(key))
    }
}
pub(crate) fn current() -> Result<Prefs, String> {
    if cfg!(test) {
        Ok(Prefs::default())
    } else {
        Prefs::local()
    }
}
pub(crate) fn check(protected: bool) -> Result<(), String> {
    if protected {
        Err("Protected by your exclusions. Review Settings before trying again.".into())
    } else {
        Ok(())
    }
}
#[derive(Default)]
pub(crate) struct Editor {
    input: String,
    status: Option<&'static str>,
    query: String,
    removing: Option<String>,
}
impl Editor {
    fn matches(&self, prefs: &Prefs) -> Vec<String> {
        let query = pasted(&self.query);
        let query = canonical(&query).unwrap_or(query);
        prefs
            .exclusions
            .iter()
            .filter(|key| key.contains(&query))
            .cloned()
            .collect()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, prefs: &mut Prefs) -> bool {
        let mut changed = false;
        egui::CollapsingHeader::new(format!("{} ({})",tr("Permanent exclusions"),prefs.exclusions.len()))
            .id_salt("permanent-exclusions").show(ui,|ui|{
            note(ui,"Protect folders or registry keys from Unlatch cleanup, including operations on a parent folder or key. Registry exclusions cover both views. Vendor uninstallers are independent.");
            if ui.add(egui::TextEdit::singleline(&mut self.input).desired_width(f32::INFINITY).hint_text(r"C:\Games\Saves    /    HKCU\Software\Example")).changed() {
                self.status = None;
                self.removing = None;
            }
            ui.horizontal_wrapped(|ui|{
                if ui.button(tr("Add exclusion")).clicked(){
                    self.removing = None;
                    match prefs.protect_path(&pasted(&self.input)){
                        Ok(added)=>{
                            changed=added;
                            self.status=if added{None}else{Some("Already protected.")};
                            self.input.clear();
                            self.query.clear();
                        }
                        Err(err)=>self.status=Some(err)
                    }
                }
                if let Some(s)=self.status{ui.colored_label(danger(),tr(s));}
            });
            if prefs.exclusions.is_empty() {return;}
            let mut reset = ui.add(egui::TextEdit::singleline(&mut self.query)
                .desired_width(f32::INFINITY).hint_text(tr("Search exclusions"))).changed();
            if !self.query.is_empty() && ui.small_button(tr("Clear search")).clicked() {
                self.query.clear();
                reset = true;
            }
            if reset {self.removing = None;}
            let matches = self.matches(prefs);
            note(ui,format!("{}  ·  {} / {}",tr("Results"),matches.len(),prefs.exclusions.len()));
            let mut list=egui::ScrollArea::vertical().max_height(210.).id_salt("saved-exclusions");
            if reset || changed {list = list.vertical_scroll_offset(0.);}
            let mut remove=None;
            list.show(ui,|ui| {
                for key in &matches {
                    ui.push_id(key,|ui| {
                        ui.separator();
                        ui.add(egui::Label::new(key).wrap().selectable(true));
                        if self.removing.as_ref() == Some(key) {
                            ui.colored_label(danger(),tr("Remove protection for this path?"));
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button(tr("Cancel")).clicked() {self.removing=None;}
                                if ui.small_button(tr("Confirm")).clicked(){
                                    remove=Some(key.clone());
                                    self.removing=None;
                                    self.status=None;
                                }
                            });
                        } else if ui.small_button(tr("Remove exclusion")).clicked() {
                            self.removing=Some(key.clone());
                        }
                    });
                }
            });
            if let Some(key)=remove{changed|=prefs.exclusions.remove(&key);}
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pasted_paths_keep_boundaries_and_registry_views() {
        let mut p = Prefs::default();
        for query in [
            r#""C:\Games\Éditeur Plus""#,
            r"Computer\HKEY_CURRENT_USER\SOFTWARE\WOW6432Node\Demo",
        ] {
            assert!(p.protect_path(&pasted(query)).unwrap());
            let editor = Editor {
                query: query.into(),
                ..Default::default()
            };
            assert_eq!(editor.matches(&p).len(), 1);
        }
        assert!(p.excludes(r"C:\Games\éditeur Plus\Saves"));
        assert!(p.excludes(r"HKCU\Software\Demo"));
        assert!(!p.excludes(r"C:\Games\Éditeur Plus Two"));
        for bad in [
            r"Computer\C:\Temp",
            r"Computer\HKLM\Other",
            r#""C:\Temp"#,
            r"\\server\folder",
            r"Computer\HKEY_CURRENT_USER\..\bad",
        ] {
            assert!(p.protect_path(&pasted(bad)).is_err(), "{bad}");
        }
        assert_eq!(p.exclusions.len(), 2);
    }

    #[test]
    fn duplicate_at_exclusion_limit_is_still_reported_as_protected() {
        let mut p = Prefs::default();
        for i in 0..MAX {
            p.protect_path(&format!(r"C:\Test\{i}")).unwrap();
        }
        assert!(!p.protect_path(r"c:\test\0").unwrap());
        assert!(p.protect_path(r"C:\Other").is_err());
    }
    #[test]
    fn protects_subtrees_and_whole_parent_moves_but_not_siblings() {
        let mut p = Prefs::default();
        p.protect_path(r"C:/Games/Alpine/Saves/").unwrap();
        p.protect_path(r"HKEY_CURRENT_USER\Software\Alpine\Store")
            .unwrap();
        for path in [
            r"c:\games\ALPINE",
            r"C:\Games\Alpine\Saves\one",
            r"HKCU\Software\Alpine",
            r"hkcu\software\alpine\store",
        ] {
            assert!(p.excludes(path), "{path}")
        }
        for path in [
            r"C:\Games\Alpine\Cache",
            r"C:\Games\Alpine\Saves2",
            r"HKLM\Software\Alpine",
            r"HKCU\Software\Alpine2",
        ] {
            assert!(!p.excludes(path), "{path}")
        }
        p.protect_path(r"HKLM\Software\Wow6432Node\Alpine").unwrap();
        assert!(p.excludes(r"HKLM\Software\Alpine"));
        let old: Prefs = serde_json::from_str("{}").unwrap();
        assert!(old.exclusions.is_empty());
        let copy: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(p.exclusions, copy.exclusions);
    }
    #[test]
    fn whole_32_bit_branch_and_both_views_stay_protected() {
        let mut p = Prefs::default();
        p.protect_path(r"HKLM\Software\WOW6432Node\").unwrap();
        assert!(p.excludes(r"HKLM\Software\Paint"));
        assert!(p.excludes(r"HKLM\Software\Wow6432Node\Paint"));
        assert!(!p.excludes(r"HKCU\Software\Paint"));
        assert!(p.exclusions.iter().all(|s| valid(s)));
        assert!(
            p.protect_path(r"HKLM\Software\WOW6432Node\Wow6432Node\App")
                .is_err()
        );
    }
    #[test]
    fn malformed_exclusions_are_rejected() {
        for key in [
            "",
            r"C:\",
            r"relative\name",
            r"\\server\share",
            r"C:\app\..\name",
            r"HKCU\Software\*",
            r"C:\name:ads",
            r"HKEY\test",
        ] {
            assert!(canonical(key).is_none(), "{key}")
        }
    }
}
