//! Top-level page routing (P8.3.1, D9): the navigation rail and phone tab bar switch
//! between these pages.

use crate::panels::settings::Tab as SettingsTab;

/// Active top-level page of the app.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Scene3d,
    Dashboard,
    List,
    Editor,
    Settings(SettingsTab),
}

/// Top-level navigation targets for the rail and tab bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum NavTarget {
    Scene3d,
    Dashboard,
    List,
    Editor,
    Theme,
    Settings,
    /// The connection dot (its popover, P8.12.3).
    Connection,
}

impl Page {
    /// The Fluent key of this page's breadcrumb label.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Scene3d => "nav-3d",
            Self::Dashboard => "nav-dashboard",
            Self::List => "nav-list",
            Self::Editor => "nav-editor",
            Self::Settings(_) => "settings-title",
        }
    }

    /// Which rail/tab-bar entry highlights for this page.
    pub fn nav_target(self) -> NavTarget {
        match self {
            Self::Scene3d => NavTarget::Scene3d,
            Self::Dashboard => NavTarget::Dashboard,
            Self::List => NavTarget::List,
            Self::Editor => NavTarget::Editor,
            Self::Settings(_) => NavTarget::Settings,
        }
    }

    /// Whether this page shows the 3D scene (and its overlays).
    pub fn is_scene(self) -> bool {
        matches!(self, Self::Scene3d)
    }

    /// Whether this page is Settings (on any tab).
    pub fn is_settings(self) -> bool {
        matches!(self, Self::Settings(_))
    }
}
