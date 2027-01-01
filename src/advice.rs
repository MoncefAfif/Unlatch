//! A recommendation explains evidence. Only the existing review can authorize a move.
use crate::style::*;
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Advice {
    Shared,
    Keep,
    Settings,
    Cache,
    Inspect,
}
impl Advice {
    pub(crate) fn choose(
        shared: bool,
        sensitive: bool,
        settings: bool,
        eligible_cache: bool,
    ) -> Self {
        if shared {
            Self::Shared
        } else if sensitive {
            Self::Keep
        } else if settings {
            Self::Settings
        } else if eligible_cache {
            Self::Cache
        } else {
            Self::Inspect
        }
    }
    pub(crate) fn show(&self, ui: &mut egui::Ui) {
        let (color, title) = match self {
            Self::Shared => (danger(), "Protect · another app may use this location."),
            Self::Keep => (danger(), "Keep · possible personal files or profiles."),
            Self::Settings => (
                accent(),
                "Review settings · restoring these may change preferences.",
            ),
            Self::Cache => (
                green(),
                "Consider quarantine · cache name and no personal file hints.",
            ),
            Self::Inspect => (
                muted(),
                "Inspect · this match alone cannot establish ownership.",
            ),
        };
        ui.colored_label(color, tr(title));
    }
}
#[cfg(test)]
mod tests {
    use super::Advice::*;
    #[test]
    fn advice_never_recommends_shared_personal_or_settings_caches() {
        assert_eq!(super::Advice::choose(true, true, true, true), Shared);
        assert_eq!(super::Advice::choose(false, true, true, true), Keep);
        assert_eq!(super::Advice::choose(false, false, true, true), Settings);
        assert_eq!(super::Advice::choose(false, false, false, true), Cache);
        assert_eq!(super::Advice::choose(false, false, false, false), Inspect);
    }
}
