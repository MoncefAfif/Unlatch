//! A protection applies both to a subtree and to operations on its ancestors.
use crate::{preferences::Prefs, style::*};
use std::path::Path;

const MAX: usize = 500;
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
}
impl Editor {
    pub fn show(&mut self, ui: &mut egui::Ui, prefs: &mut Prefs) -> bool {
        let mut changed = false;
        ui.collapsing(format!("{} ({})",tr("Permanent exclusions"),prefs.exclusions.len()),|ui|{
            note(ui,"Protect folders or registry keys from Unlatch cleanup, including operations on a parent folder or key. Registry exclusions cover both views. Vendor uninstallers are independent.");
            ui.add(egui::TextEdit::singleline(&mut self.input).char_limit(4096).desired_width(f32::INFINITY).hint_text(r"C:\Games\Saves    /    HKCU\Software\Example"));
            ui.horizontal_wrapped(|ui|{
                if ui.button(tr("Add exclusion")).clicked(){
                    match prefs.protect_path(&self.input){
                        Ok(added)=>{changed=added; self.status=if added{None}else{Some("Already protected.")};self.input.clear();}
                        Err(err)=>self.status=Some(err)
                    }
                }
                if let Some(s)=self.status{ui.colored_label(danger(),tr(s));}
            });
            let mut remove=None;
            for key in &prefs.exclusions{
                ui.horizontal_wrapped(|ui|{
                    if ui.small_button(tr("Remove exclusion")).clicked(){remove=Some(key.clone())}
                    ui.add(egui::Label::new(key).wrap().selectable(true));
                });
            }
            if let Some(key)=remove{changed|=prefs.exclusions.remove(&key);}
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
