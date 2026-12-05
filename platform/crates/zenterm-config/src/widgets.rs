//! `widgets.toml` schema and the default widget rail.

use serde::{Deserialize, Serialize};
use zenterm_view_api::view_kind;

/// Placeholder resolved by the host to the hot-window CWD. Defaults use this
/// instead of `~` so a files widget never silently opens the home directory.
pub const HOT_CWD: &str = "$HOT_CWD";

/// Upper bound on configured widgets.
pub(crate) const MAX_WIDGETS: usize = 64;

/// One launcher widget in the rail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetDef {
    /// Unique id.
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub icon: String,
    /// Block view kind (see `zenterm_view_api::view_kind`).
    pub view: String,
    /// Initial file/directory; [`HOT_CWD`] means "follow the hot window".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Sort key (ascending).
    #[serde(default)]
    pub order: i32,
}

impl WidgetDef {
    fn new(id: &str, label: &str, icon: &str, view: &str, file: Option<&str>, order: i32) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
            icon: icon.to_owned(),
            view: view.to_owned(),
            file: file.map(str::to_owned),
            order,
        }
    }
}

/// The built-in rail: terminal, files (following the hot CWD), sysinfo, processes.
pub fn default_widgets() -> Vec<WidgetDef> {
    vec![
        WidgetDef::new("terminal", "Terminal", "terminal", view_kind::TERM, None, 0),
        WidgetDef::new("files", "Files", "folder", view_kind::FILES, Some(HOT_CWD), 10),
        WidgetDef::new("sysinfo", "System", "gauge", view_kind::SYSINFO, None, 20),
        WidgetDef::new("processes", "Processes", "list", view_kind::PROCESSES, None, 30),
    ]
}

/// On-disk shape of `widgets.toml`: `[[widget]]` tables. A file without any
/// `[[widget]]` keeps the defaults.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct WidgetsFile {
    pub(crate) widget: Option<Vec<WidgetDef>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_hot_cwd_not_home() {
        let w = default_widgets();
        let ids: Vec<_> = w.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["terminal", "files", "sysinfo", "processes"]);
        let files = w.iter().find(|w| w.view == "files").unwrap();
        assert_eq!(files.file.as_deref(), Some(HOT_CWD));
        assert!(w.iter().all(|w| w.file.as_deref() != Some("~")));
    }

    #[test]
    fn parse_widgets_file() {
        let f: WidgetsFile = toml::from_str(
            "[[widget]]\nid = \"t\"\nview = \"term\"\n\n[[widget]]\nid = \"f\"\nview = \"files\"\nfile = \"$HOT_CWD\"\norder = -1\n",
        )
        .unwrap();
        let w = f.widget.unwrap();
        assert_eq!(w.len(), 2);
        assert_eq!(w[1].order, -1);
        assert!(toml::from_str::<WidgetsFile>("").unwrap().widget.is_none());
        assert!(toml::from_str::<WidgetsFile>("[[widget]]\nid=\"x\"\nview=\"t\"\nbogus=1").is_err());
        assert!(
            toml::from_str::<WidgetsFile>("[[widget]]\nid=\"x\"").is_err(),
            "view is required"
        );
    }
}
