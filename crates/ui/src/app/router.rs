//! Navigation history (design system v2 §6, ADR 0061): the pages the user went through,
//! so browser back, the Android back gesture, the mouse back button and Esc on an
//! otherwise empty screen go back the way the user came; plus the deep-link contract
//! (`?page=&room=&show=&view=`) that the web client, notifications and the iOS app use.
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

/// A parsed deep link (design system v2 §6). Every part is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeepLink {
    pub page: Option<Page>,
    /// A room id: frame that room in the 3D view.
    pub room: Option<String>,
    /// An entity id (`light.kitchen`) or object id: fly to it and open its panel.
    pub show: Option<String>,
    /// A saved view's name.
    pub view: Option<String>,
}

impl DeepLink {
    /// Parses a URL query (`page=3d&room=kitchen`, with or without the leading `?`, or a
    /// whole `floorlight://open?...` URL). Unknown keys and values are ignored; values
    /// are percent-decoded.
    pub fn parse(query: &str) -> Self {
        let q = query.split_once('?').map_or(query, |(_, q)| q);
        let q = q.split('#').next().unwrap_or_default();
        let mut link = Self::default();
        for pair in q.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let v = percent_decode(v);
            if v.is_empty() {
                continue;
            }
            match k {
                "page" => link.page = page_from(&v),
                "room" => link.room = Some(v),
                "show" => link.show = Some(v),
                "view" => link.view = Some(v),
                _ => {}
            }
        }
        if link.page.is_none()
            && (link.room.is_some() || link.show.is_some() || link.view.is_some())
        {
            link.page = Some(Page::Scene3d);
        }
        link
    }

    /// Whether the link asks for anything.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// The query string of a page (`page=dashboard`), for the browser address bar.
    pub fn query_of(page: Page) -> &'static str {
        match page {
            Page::Scene3d => "page=3d",
            Page::Dashboard => "page=dashboard",
            Page::List => "page=list",
            Page::Editor => "page=editor",
            Page::Settings(_) => "page=settings",
        }
    }
}

/// `search` (`?demo&page=3d`) with its `page` parameter replaced by `page_query`
/// (`page=dashboard`); every other parameter (`demo`, `gallery`, `stats`, …) stays.
pub fn with_page_param(search: &str, page_query: &str) -> String {
    let mut out = String::from("?");
    for p in search
        .trim_start_matches('?')
        .split('&')
        .filter(|p| !p.is_empty() && !p.starts_with("page="))
    {
        out.push_str(p);
        out.push('&');
    }
    out.push_str(page_query);
    out
}

fn page_from(v: &str) -> Option<Page> {
    Some(match v {
        "3d" | "scene" => Page::Scene3d,
        "dashboard" => Page::Dashboard,
        "list" | "devices" => Page::List,
        "editor" => Page::Editor,
        "settings" => Page::Settings(Tab::default()),
        _ => return None,
    })
}

/// `%41` and `+` decoded; invalid escapes stay as they are.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = |c: u8| (c as char).to_digit(16);
                match (hex(b[i + 1]), hex(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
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
    fn deep_links_parse_every_form() {
        let l = DeepLink::parse("floorlight://open?page=dashboard&x=1");
        assert_eq!(l.page, Some(Page::Dashboard));
        let l = DeepLink::parse("?room=k%C3%BCche&show=light.living+lamp");
        assert_eq!(l.page, Some(Page::Scene3d), "room/show imply the 3D view");
        assert_eq!(l.room.as_deref(), Some("küche"));
        assert_eq!(l.show.as_deref(), Some("light.living lamp"));
        assert!(DeepLink::parse("").is_empty());
        assert!(DeepLink::parse("?page=nope").is_empty());
        assert_eq!(
            DeepLink::parse("view=Home#top").view.as_deref(),
            Some("Home")
        );
        assert_eq!(DeepLink::parse("page=devices").page, Some(Page::List));
    }

    #[test]
    fn broken_escapes_stay_literal() {
        assert_eq!(percent_decode("50%"), "50%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("a%2"), "a%2");
    }

    #[test]
    fn the_page_parameter_is_replaced_and_others_stay() {
        assert_eq!(with_page_param("", "page=3d"), "?page=3d");
        assert_eq!(
            with_page_param("?demo&page=list&stats", "page=dashboard"),
            "?demo&stats&page=dashboard"
        );
    }

    #[test]
    fn page_queries_round_trip() {
        for p in [Page::Scene3d, Page::Dashboard, Page::List, Page::Editor] {
            assert_eq!(DeepLink::parse(DeepLink::query_of(p)).page, Some(p));
        }
    }
}
