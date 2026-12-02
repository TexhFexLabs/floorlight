//! The entity picker (P2.2.7): search by name, id or domain; filtered to what the object
//! accepts; prefix matches first.

use floorlight_house::{LampKind, ObjectKind, SensorKind};
use floorlight_protocol::{EntityInfo, EntityRef, SourceId};
use floorlight_ui::editor::picker::{EntityPicker, Target, accepts};

fn info(id: &str, name: &str) -> EntityInfo {
    EntityInfo {
        id: EntityRef::new(SourceId(0), id),
        name: name.into(),
        device: None,
        device_id: None,
        platform: None,
        category: None,
        hidden: false,
    }
}

fn items() -> Vec<EntityInfo> {
    vec![
        info("light.kitchen", "Kitchen ceiling"),
        info("switch.kettle", "Kettle"),
        info("light.living", "Living room"),
        info("sensor.kitchen_temp", "Kitchen temperature"),
        info("binary_sensor.front_door", "Front door"),
    ]
}

fn ids(list: &[EntityInfo], found: &[usize]) -> Vec<String> {
    found
        .iter()
        .map(|&i| list[i].id.id.as_str().to_owned())
        .collect()
}

#[test]
fn ranks_prefix_first() {
    let list = items();
    let all = |_: &str| true;
    // "kit": id prefix (none), name prefix (Kitchen …), then other matches
    let found = EntityPicker::filter(&list, "kit", &all);
    assert_eq!(ids(&list, &found), ["light.kitchen", "sensor.kitchen_temp"]);
    // "door": no prefix match, found inside the name
    let found = EntityPicker::filter(&list, "door", &all);
    assert_eq!(ids(&list, &found), ["binary_sensor.front_door"]);
    // id prefix beats name prefix
    let found = EntityPicker::filter(&list, "light", &all);
    assert_eq!(ids(&list, &found), ["light.kitchen", "light.living"]);
    // case-insensitive, matches the domain too
    let found = EntityPicker::filter(&list, "SWITCH", &all);
    assert_eq!(ids(&list, &found), ["switch.kettle"]);
    // empty query lists everything accepted
    assert_eq!(EntityPicker::filter(&list, "", &all).len(), 5);
}

#[test]
fn filters_by_domain() {
    let list = items();
    let lamp = accepts(&Target::Object(ObjectKind::Lamp(LampKind::Ceiling)));
    assert_eq!(
        ids(&list, &EntityPicker::filter(&list, "", &*lamp)),
        ["light.kitchen", "light.living"]
    );
    let contact = accepts(&Target::OpeningContact);
    assert_eq!(
        ids(&list, &EntityPicker::filter(&list, "", &*contact)),
        ["binary_sensor.front_door"]
    );
    let climate = accepts(&Target::Object(ObjectKind::Sensor(SensorKind::Climate)));
    assert_eq!(
        ids(&list, &EntityPicker::filter(&list, "", &*climate)),
        ["sensor.kitchen_temp", "binary_sensor.front_door"]
    );
    let block = accepts(&Target::Object(ObjectKind::Box));
    let found = ids(&list, &EntityPicker::filter(&list, "", &*block));
    assert!(found.contains(&"switch.kettle".to_string()));
    assert!(!found.iter().any(|f| f.starts_with("sensor.")));
}

#[test]
fn at_most_50_results() {
    let list: Vec<EntityInfo> = (0..80).map(|i| info(&format!("light.l{i}"), "x")).collect();
    assert_eq!(EntityPicker::filter(&list, "", &|_: &str| true).len(), 50);
}
