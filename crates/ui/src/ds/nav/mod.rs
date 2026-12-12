//! Navigation components (P8.1.8, design spec §5.1): the rail, the phone tab bar, the
//! header and the settings side navigation. They take item slices and return the id of the
//! item that was clicked.

mod header;
mod navtabs;
pub mod palette;
mod rail;
mod sidenav;
mod tabbar;
mod theme_popover;

pub use header::{Header, HeaderOut};
pub use navtabs::NavTabs;
pub use rail::{NavItem, NavRail};
pub use sidenav::{SideGroup, SideItem, SideNav};
pub use tabbar::TabBar;
pub use theme_popover::{ThemePopover, ThemePopoverOut};
