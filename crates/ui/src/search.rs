//! The command palette's index and scoring (P8.5.3, design spec U7, plan decision D19).
//!
//! The index holds rooms, objects, unbound entities, server dashboards and pages. It is
//! rebuilt only when the house revision, the entity count, the dashboards or the language
//! change, never per frame. A query is a subsequence match over the folded label and its
//! aliases (lowercase, umlauts folded): 100 for a prefix, +15 per consecutive run, +20 per
//! word start, −1 per gap; ties go to the kind (Room > Object > Entity > Page > Action).

use floorlight_core::Replica;
use floorlight_house::{House, ObjectId};
use floorlight_protocol::EntityRef;

use crate::I18n;
use crate::app::page::Page;
use crate::ds::icon::Icon;
use crate::panels::settings::Tab;

/// At most this many results.
pub const MAX_RESULTS: usize = 50;

/// What a result is; the order is the tie-break priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Room,
    Object,
    Entity,
    Page,
    Action,
}

/// What Enter on a result does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Fly to the room.
    Room {
        floor: usize,
        room: usize,
    },
    /// Toggle a switchable object, otherwise fly to it and open its panel.
    Object(ObjectId),
    /// Toggle a switchable entity.
    Entity(EntityRef),
    Page(Page),
    /// A server's dashboard page.
    Dashboard(Box<str>),
    /// The 3D home view.
    HomeView,
    /// Settings → Devices with a new pairing code (admin, P8.12.3).
    PairDevice,
}

/// One searchable thing.
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub label: String,
    pub sub: String,
    pub icon: Icon,
    pub target: Target,
    /// The folded label first, then aliases (ids).
    keys: Vec<String>,
}

/// Lowercases and folds German umlauts and ß ("Küche" → "kuche").
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'á' | 'â' => out.push('a'),
            'ö' | 'ò' | 'ó' | 'ô' => out.push('o'),
            'ü' | 'ù' | 'ú' | 'û' => out.push('u'),
            'é' | 'è' | 'ê' => out.push('e'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

fn word_start(hay: &[char], i: usize) -> bool {
    i == 0 || !hay[i - 1].is_alphanumeric()
}

/// The score of the folded query `q` in the folded text `hay`, or `None` when `q` is no
/// subsequence of it (D19).
pub fn score(q: &str, hay: &str) -> Option<i32> {
    let q: Vec<char> = q.chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let h: Vec<char> = hay.chars().collect();
    let mut s = 0;
    let mut hi = 0;
    let mut last: Option<usize> = None;
    for (qi, qc) in q.iter().enumerate() {
        // prefer a word start for this character, else the next match
        let next = (hi..h.len()).find(|&i| h[i] == *qc)?;
        let at_word = (next..h.len()).find(|&i| h[i] == *qc && word_start(&h, i));
        let pos = match (last, at_word) {
            // keep a run going rather than jumping to a word start
            (Some(l), _) if next == l + 1 => next,
            (_, Some(w)) if qi == 0 || w <= next + 8 => w,
            _ => next,
        };
        if word_start(&h, pos) {
            s += 20;
        }
        match last {
            Some(l) if pos == l + 1 => s += 15,
            Some(l) => s -= (pos - l - 1) as i32,
            None => s -= pos as i32,
        }
        last = Some(pos);
        hi = pos + 1;
    }
    if h.iter().zip(&q).all(|(a, b)| a == b) && h.len() >= q.len() {
        s += 100;
    }
    Some(s)
}

/// The index; [`SearchIndex::ensure`] rebuilds it only when its inputs changed.
#[derive(Default)]
pub struct SearchIndex {
    items: Vec<Item>,
    key: Option<(u64, usize, usize, String, bool, u64)>,
    builds: u32,
}

const SWITCHABLE: [&str; 4] = ["light", "switch", "fan", "input_boolean"];

/// Whether Enter toggles an entity of this domain.
pub fn switchable(e: &EntityRef) -> bool {
    SWITCHABLE.contains(&e.domain())
}

impl SearchIndex {
    /// How often the index was built (tests).
    pub fn builds(&self) -> u32 {
        self.builds
    }

    /// Rebuilds when the house revision, the entity count, the dashboards, the language or
    /// the admin flag changed; returns whether it did.
    pub fn ensure(
        &mut self,
        house_rev: u64,
        house: &House,
        hidden: &crate::hidden::Hidden,
        replica: &Replica,
        i18n: &I18n,
        admin: bool,
    ) -> bool {
        let dash = replica.dashboards().map_or(0, |d| d.servers.len());
        let key = (
            house_rev,
            replica.entities().count(),
            dash,
            i18n.lang().to_owned(),
            admin,
            hidden.generation(),
        );
        if self.key.as_ref() == Some(&key) {
            return false;
        }
        self.key = Some(key);
        self.items = build(house, hidden, replica, i18n, admin);
        self.builds += 1;
        true
    }

    /// The best results for the query, best first (at most [`MAX_RESULTS`]); an empty
    /// query lists the pages.
    pub fn query(&self, q: &str) -> Vec<&Item> {
        self.query_indices(q)
            .into_iter()
            .map(|i| &self.items[i])
            .collect()
    }

    /// [`SearchIndex::query`] as indices into the items (the palette keeps these).
    pub fn query_indices(&self, q: &str) -> Vec<usize> {
        let q = fold(q.trim());
        if q.is_empty() {
            return self
                .items
                .iter()
                .enumerate()
                .filter(|(_, i)| i.kind == Kind::Page)
                .map(|(n, _)| n)
                .take(MAX_RESULTS)
                .collect();
        }
        let mut hits: Vec<(i32, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(n, i)| {
                i.keys
                    .iter()
                    .filter_map(|k| score(&q, k))
                    .max()
                    .map(|s| (s, n))
            })
            .collect();
        hits.sort_by(|a, b| {
            let (x, y) = (&self.items[a.1], &self.items[b.1]);
            b.0.cmp(&a.0)
                .then(x.kind.cmp(&y.kind))
                .then_with(|| x.label.cmp(&y.label))
        });
        hits.into_iter().take(MAX_RESULTS).map(|(_, n)| n).collect()
    }

    /// The item at `i`.
    pub fn item(&self, i: usize) -> Option<&Item> {
        self.items.get(i)
    }
}

fn item(
    kind: Kind,
    label: String,
    sub: String,
    icon: Icon,
    target: Target,
    aliases: &[&str],
) -> Item {
    let mut keys = vec![fold(&label)];
    keys.extend(aliases.iter().filter(|a| !a.is_empty()).map(|a| fold(a)));
    Item {
        kind,
        label,
        sub,
        icon,
        target,
        keys,
    }
}

fn object_icon(o: &floorlight_house::Object) -> Icon {
    use floorlight_house::ObjectKind;
    match &o.kind {
        ObjectKind::Lamp(_) => Icon::Lamp,
        ObjectKind::Server => Icon::Server,
        _ => match o.entity.as_ref().map(|e| e.to_ref()) {
            Some(e) if e.domain() == "media_player" => Icon::Tv,
            Some(e) if e.domain() == "light" => Icon::Lightbulb,
            Some(e) if e.domain() == "fan" => Icon::Fan,
            Some(e) if e.domain() == "lock" => Icon::Lock,
            Some(e) if e.domain() == "climate" => Icon::Thermometer,
            _ => Icon::Box,
        },
    }
}

fn build(
    house: &House,
    hidden: &crate::hidden::Hidden,
    replica: &Replica,
    i18n: &I18n,
    admin: bool,
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut bound: Vec<EntityRef> = Vec::new();
    let room_word = i18n.t("search-kind-room").into_owned();
    for (fi, f) in house.floors.iter().enumerate() {
        // hidden floors and rooms are not found on this device (P10.6.3)
        if hidden.floor(fi) {
            continue;
        }
        let floor_name = if f.name.trim().is_empty() {
            f.id.as_str().to_owned()
        } else {
            f.name.clone()
        };
        for (ri, r) in f.rooms.iter().enumerate() {
            if hidden.room(r.id.as_str()) {
                continue;
            }
            items.push(item(
                Kind::Room,
                r.name.clone(),
                format!("{room_word} · {floor_name}"),
                Icon::LayoutGrid,
                Target::Room {
                    floor: fi,
                    room: ri,
                },
                &[r.id.as_str()],
            ));
        }
        for o in &f.objects {
            if hidden.point(house, fi, o.pos.0, o.pos.1) {
                continue;
            }
            let entity = o.entity.as_ref().map(|e| e.to_ref());
            let name = entity
                .as_ref()
                .and_then(|e| {
                    replica
                        .view(e)
                        .map(|s| crate::panel::display_name(e, s).to_owned())
                })
                .unwrap_or_else(|| o.id.as_str().to_owned());
            let room = floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1))
                .map(|r| r.name.clone());
            let sub = match room {
                Some(r) => format!("{r} · {floor_name}"),
                None => floor_name.clone(),
            };
            let id_alias = entity.as_ref().map_or("", |e| e.id.as_str());
            items.push(item(
                Kind::Object,
                name,
                sub,
                object_icon(o),
                Target::Object(o.id.clone()),
                &[o.id.as_str(), id_alias],
            ));
            if let Some(e) = entity {
                bound.push(e);
            }
        }
    }
    // entities no object shows (switchable ones can be toggled from here)
    for (e, s) in replica.entities() {
        if bound.contains(e) || hidden.entity(e) {
            continue;
        }
        let name = crate::panel::display_name(e, s).to_owned();
        items.push(item(
            Kind::Entity,
            name,
            e.id.as_str().to_owned(),
            if switchable(e) {
                Icon::Power
            } else {
                Icon::Activity
            },
            Target::Entity(e.clone()),
            &[e.id.as_str()],
        ));
    }
    let page_word = i18n.t("search-kind-page").into_owned();
    let mut page = |label: String, icon: Icon, target: Target, alias: &str| {
        items.push(item(
            Kind::Page,
            label,
            page_word.clone(),
            icon,
            target,
            &[alias],
        ));
    };
    page(
        i18n.t("nav-3d").into_owned(),
        Icon::Box,
        Target::Page(Page::Scene3d),
        "3d",
    );
    page(
        i18n.t("nav-dashboard").into_owned(),
        Icon::LayoutGrid,
        Target::Page(Page::Dashboard),
        "dashboard",
    );
    page(
        i18n.t("nav-list").into_owned(),
        Icon::List,
        Target::Page(Page::List),
        "list",
    );
    if admin {
        page(
            i18n.t("nav-editor").into_owned(),
            Icon::PencilRuler,
            Target::Page(Page::Editor),
            "editor",
        );
    }
    let settings = i18n.t("settings-title").into_owned();
    for tab in Tab::ALL {
        if tab.admin_only() && !admin {
            continue;
        }
        page(
            format!("{settings} · {}", i18n.t(tab.label_key())),
            Icon::SlidersHorizontal,
            Target::Page(Page::Settings(tab)),
            "settings",
        );
    }
    for s in replica.dashboards().map_or(&[][..], |d| &d.servers[..]) {
        items.push(item(
            Kind::Page,
            s.name.to_string(),
            i18n.t("nav-dashboard").into_owned(),
            Icon::Server,
            Target::Dashboard(s.id.clone()),
            &[s.id.as_ref()],
        ));
    }
    items.push(item(
        Kind::Action,
        i18n.t("search-home-view").into_owned(),
        i18n.t("search-kind-action").into_owned(),
        Icon::House,
        Target::HomeView,
        &["home"],
    ));
    if admin {
        items.push(item(
            Kind::Action,
            i18n.t("devices-pair").into_owned(),
            i18n.t("search-kind-action").into_owned(),
            Icon::Smartphone,
            Target::PairDevice,
            &["pair", "koppeln", "code"],
        ));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_starts_and_runs_count() {
        let a = score("ws", &fold("Wohnzimmer Stehlampe")).unwrap();
        let b = score("ws", &fold("Gewürzschrank")).unwrap();
        assert!(a > b, "{a} > {b}");
    }
}
