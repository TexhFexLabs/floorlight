//! Navigation history (design system v2 §6, ADR 0061): the pages the user went through,
//! so browser back, the Android back gesture, the mouse back button and Esc on an
//! otherwise empty screen go back the way the user came; plus the address-bar spelling of
//! a page in the deep-link contract of ADR 0073 (`floorlight_core::deeplink`).
//!
//! The router is pure: the shell asks it where to go and still runs its own guards
//! (unsaved settings or editor changes) before it moves.

use crate::app::page::Page;
use crate::panels::settings::Tab;

/// The most entries kept; the oldest go first.
const MAX_DEPTH: usize = 32;

/// The back stack of pages. The last entry is the current page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Router {
    stack: Vec<Page>,
}

impl Default for Router {
    fn default() -> Self {
        Self::new(Page::Scene3d)
    }
}

impl Router {
    pub fn new(start: Page) -> Self {
        let mut stack = Vec::with_capacity(MAX_DEPTH);
        stack.push(start);
        Self { stack }
    }

    /// The current page.
    pub fn current(&self) -> Page {
        self.stack.last().copied().unwrap_or_default()
    }

    /// Whether there is a page to go back to.
    pub fn can_go_back(&self) -> bool {
        self.stack.len() > 1
    }

    /// The page [`Self::back`] would return to, without moving.
    pub fn previous(&self) -> Option<Page> {
        self.stack.len().checked_sub(2).map(|i| self.stack[i])
    }

    /// Records a move to `page`. Moving to the current page does nothing; moving to the
    /// page just before the current one counts as going back, so a back-and-forth does
    /// not grow the stack. Another settings tab replaces the current settings entry, so
    /// back leaves Settings instead of walking through every tab.
    pub fn push(&mut self, page: Page) {
        if self.current() == page {
            return;
        }
        if self.previous() == Some(page) {
            self.stack.pop();
            return;
        }
        if self.current().is_settings() && page.is_settings() {
            if let Some(last) = self.stack.last_mut() {
                *last = page;
            }
            return;
        }
        if self.stack.len() == MAX_DEPTH {
            self.stack.remove(0);
        }
        self.stack.push(page);
    }

    /// Goes back one page and returns it; `None` at the first page.
    pub fn back(&mut self) -> Option<Page> {
        if !self.can_go_back() {
            return None;
        }
        self.stack.pop();
        Some(self.current())
    }

    /// Forgets the history and starts over at `page` (a house switch, a deep link).
    pub fn reset(&mut self, page: Page) {
        self.stack.clear();
        self.stack.push(page);
    }
}

/// The query string of a page (`page=dashboard`) for the browser address bar, in the deep
/// link spelling of ADR 0073 (the editor has no deep link; it shows as the 3D view).
pub fn page_query(page: Page) -> &'static str {
    match page {
        Page::Scene3d | Page::Editor => "page=3d",
        Page::Dashboard => "page=dashboard",
        Page::List => "page=list",
        Page::Settings(_) => "page=settings",
    }
}

/// The page a deep link's `page` names.
pub fn page_of(p: floorlight_core::deeplink::DeepPage) -> Page {
    use floorlight_core::deeplink::DeepPage;
    match p {
        DeepPage::Scene3d => Page::Scene3d,
        DeepPage::Dashboard => Page::Dashboard,
        DeepPage::List => Page::List,
        DeepPage::Settings => Page::Settings(Tab::default()),
    }
}

/// `search` (`?demo&page=3d`) with its `page` parameter replaced by `page_query`
/// (`page=dashboard`). A deep link's `room`, `show` and `view` go (they ran once; a
/// reload must not run them again); every other parameter (`demo`, `gallery`, `stats`,
/// …) stays.
pub fn with_page_param(search: &str, page_query: &str) -> String {
    let mut out = String::from("?");
    for p in search.trim_start_matches('?').split('&').filter(|p| {
        !p.is_empty()
            && !["page=", "room=", "show=", "view="]
                .iter()
                .any(|k| p.starts_with(k))
    }) {
        out.push_str(p);
        out.push('&');
    }
    out.push_str(page_query);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_returns_the_way_the_user_came() {
        let mut r = Router::default();
        r.push(Page::Dashboard);
        r.push(Page::List);
        assert_eq!(r.back(), Some(Page::Dashboard));
        assert_eq!(r.back(), Some(Page::Scene3d));
        assert_eq!(r.back(), None, "the first page has no back");
        assert_eq!(r.current(), Page::Scene3d);
    }

    #[test]
    fn going_to_the_previous_page_pops_instead_of_growing() {
        let mut r = Router::default();
        for _ in 0..10 {
            r.push(Page::Dashboard);
            r.push(Page::Scene3d);
        }
        assert!(!r.can_go_back());
    }

    #[test]
    fn settings_tabs_replace_each_other() {
        let mut r = Router::default();
        r.push(Page::Settings(Tab::Device));
        r.push(Page::Settings(Tab::Hub));
        assert_eq!(r.current(), Page::Settings(Tab::Hub));
        assert_eq!(r.back(), Some(Page::Scene3d), "back leaves Settings");
    }

    #[test]
    fn the_stack_is_capped() {
        let mut r = Router::default();
        for i in 0..100 {
            r.push(if i % 3 == 0 {
                Page::List
            } else if i % 3 == 1 {
                Page::Dashboard
            } else {
                Page::Editor
            });
        }
        let mut n = 0;
        while r.back().is_some() {
            n += 1;
        }
        assert!(n < MAX_DEPTH);
    }

    #[test]
    fn the_page_parameter_is_replaced_and_others_stay() {
        assert_eq!(with_page_param("", "page=3d"), "?page=3d");
        assert_eq!(
            with_page_param("?demo&page=list&stats", "page=dashboard"),
            "?demo&stats&page=dashboard"
        );
        assert_eq!(
            with_page_param("?room=kueche&show=light.a&view=Home&stats", "page=3d"),
            "?stats&page=3d",
            "a deep link runs once"
        );
    }

    #[test]
    fn page_queries_round_trip_through_the_deep_link_contract() {
        for p in [Page::Scene3d, Page::Dashboard, Page::List] {
            let link = floorlight_core::deeplink::DeepLink::parse(page_query(p)).unwrap();
            assert_eq!(link.page.map(page_of), Some(p));
        }
    }
}
