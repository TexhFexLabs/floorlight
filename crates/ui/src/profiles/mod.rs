//! Widget profiles (P4.3.1): device-specific extras on a station widget — a badge, an
//! accent colour, importance and panel content.

pub mod hydronode;

use floorlight_core::Replica;
use floorlight_house::StationBinding;
use floorlight_protocol::EntityRef;

use crate::I18n;
use crate::overlay::Importance;

/// How serious a badge is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Severity {
    None,
    Info,
    Warning,
    High,
    Critical,
}

/// A count with a severity, shown on the widget.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Badge {
    pub count: u32,
    pub severity: Severity,
}

/// What a profile's panel gets.
pub struct ProfileCtx<'a> {
    pub replica: &'a Replica,
    pub binding: &'a StationBinding,
    pub i18n: &'a I18n,
}

/// Device-specific extras for a station.
pub trait WidgetProfile: Send + Sync {
    fn id(&self) -> &'static str;
    /// Whether the profile applies to a device with these entities.
    fn matches(&self, entities: &[EntityRef]) -> bool;
    fn accent(&self, _replica: &Replica, _b: &StationBinding) -> Option<egui::Color32> {
        None
    }
    fn badge(&self, _replica: &Replica, _b: &StationBinding) -> Option<Badge> {
        None
    }
    fn importance(&self, _replica: &Replica, _b: &StationBinding) -> Importance {
        Importance::Normal
    }
    fn panel(&self, _ui: &mut egui::Ui, _ctx: &mut ProfileCtx<'_>) {}
    /// HA event types the profile reads.
    fn events(&self) -> &'static [&'static str] {
        &[]
    }
}

/// The known profiles.
#[derive(Default)]
pub struct ProfileRegistry {
    profiles: Vec<Box<dyn WidgetProfile>>,
}

impl ProfileRegistry {
    /// The built-in profiles: HydroNode (P4.3.2).
    pub fn builtin() -> Self {
        let mut r = Self::default();
        r.register(Box::new(hydronode::HydroNode));
        r
    }

    pub fn register(&mut self, p: Box<dyn WidgetProfile>) {
        self.profiles.push(p);
    }

    /// The explicit profile, else the first that matches the binding's entities.
    pub fn resolve(&self, b: &StationBinding) -> Option<&dyn WidgetProfile> {
        if let Some(id) = &b.profile {
            return self
                .profiles
                .iter()
                .find(|p| p.id() == &**id)
                .map(AsRef::as_ref);
        }
        let entities: Vec<EntityRef> = b.entities.iter().map(|e| e.to_ref()).collect();
        self.profiles
            .iter()
            .find(|p| p.matches(&entities))
            .map(AsRef::as_ref)
    }
}
