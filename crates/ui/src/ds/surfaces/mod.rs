//! Surface components (P8.1.8, design spec §4.6): cards, sections, glass panels, bars,
//! popovers, sheets, banners, toasts, the unsaved-changes bar and the small display pieces.

mod banner;
mod card;
mod dialog;
mod dirty;
mod glass;
mod misc;
mod popover;
mod sheet;
mod toasts;

pub use banner::{Banner, BannerKind, Toast};
pub use card::{Card, KeyValueGrid, Section};
pub use dialog::Dialog;
pub use dirty::{DirtyAction, DirtyBar};
pub use glass::{
    BackdropTex, FloatingBar, GlassPanel, glass_rects, glass_shapes, paint_floating, paint_glass,
    set_backdrop,
};
pub use misc::{Avatar, Chip, EmptyState, Pill, Skeleton, StatusDot};
pub use popover::{Popover, PopoverPlace};
pub use sheet::{Sheet, SheetState, Snap};
pub use toasts::Toasts;
