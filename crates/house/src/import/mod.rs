//! Importers (ADR 0016, ADR 0027): other house formats into a [`House`]. Native only; each
//! format sits behind its own feature.

use std::collections::BTreeMap;
use std::fmt;

use crate::model::{House, HouseError};

#[cfg(feature = "import-roomplan")]
pub mod roomplan;
#[cfg(feature = "import-sh3d")]
pub mod sh3d;

/// A house format floorlight can read.
pub trait Importer {
    /// Stable id (`"sh3d"`).
    fn id(&self) -> &'static str;
    /// File extensions, lower case, without the dot.
    fn extensions(&self) -> &'static [&'static str];
    fn import(&self, bytes: &[u8]) -> Result<Import, ImportError>;
}

/// An imported house and what happened on the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub house: House,
    pub report: ImportReport,
}

/// Counts of what was imported, and what was skipped (by reason or element name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub floors: u32,
    pub walls: u32,
    pub openings: u32,
    pub rooms: u32,
    pub objects: u32,
    pub skipped: BTreeMap<Box<str>, u32>,
}

impl ImportReport {
    pub fn skip(&mut self, what: &str) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportError {
    /// The file is not a zip archive.
    NotAZip(String),
    /// The archive has no `Home.xml`.
    NoHomeXml,
    Xml(String),
    /// A JSON scan (RoomPlan) cannot be read.
    Json(String),
    /// The file type has no importer.
    Unsupported(String),
    /// The file is larger than the importer accepts.
    TooLarge(String),
    Invalid(HouseError),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAZip(e) => write!(f, "not a Sweet Home 3D file (no zip archive): {e}"),
            Self::NoHomeXml => f.write_str(
                "the file has no Home.xml; save it again with Sweet Home 3D 5.3 or newer",
            ),
            Self::Xml(e) => write!(f, "Home.xml cannot be read: {e}"),
            Self::Json(e) => write!(f, "the scan cannot be read: {e}"),
            Self::Unsupported(ext) => write!(f, "no importer for `{ext}` files"),
            Self::TooLarge(why) => write!(f, "the file is too large to import: {why}"),
            Self::Invalid(e) => write!(f, "the imported house is invalid: {e}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Drops the openings and walls of `floor` whose geometry does not build (counted in
/// `report`), so an imported house always builds. Shared by the importers.
#[cfg(any(feature = "import-sh3d", feature = "import-roomplan"))]
pub(crate) fn repair_floor(floor: &mut crate::model::Floor, report: &mut ImportReport) {
    use crate::walls::GeometryError;
    let budget =
        floor.walls.len() + floor.walls.iter().map(|w| w.openings.len()).sum::<usize>() + 1;
    for _ in 0..budget {
        match crate::floors::build_floor_geometry(floor) {
            Ok(_) => break,
            Err(GeometryError::InvalidOpening { id }) => {
                for w in &mut floor.walls {
                    w.openings.retain(|o| *o.id.0 != *id);
                }
                report.skip("opening-does-not-fit");
            }
            Err(GeometryError::DegenerateWall { id }) => {
                floor.walls.retain(|w| *w.id.0 != *id);
                report.skip("wall-does-not-fit");
            }
        }
    }
}

/// Imports a file from its bytes, by the extension of `name` (case-insensitive): a
/// floorlight house (`.ron`) as it is, a Sweet Home 3D plan (`.sh3`) where the importer is
/// built in (native only). The web panel has no file system and uses this (1.0.2); the
/// native app reads the file and calls it too.
pub fn import_bytes(name: &str, bytes: &[u8]) -> Result<Import, ImportError> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "ron" {
        let text =
            std::str::from_utf8(bytes).map_err(|e| ImportError::Xml(format!("{name}: {e}")))?;
        let house = crate::model::from_ron_str(text).map_err(ImportError::Invalid)?;
        let mut report = ImportReport::default();
        for f in &house.floors {
            report.floors += 1;
            report.walls += f.walls.len() as u32;
            report.openings += f.walls.iter().map(|w| w.openings.len() as u32).sum::<u32>();
            report.rooms += f.rooms.len() as u32;
            report.objects += f.objects.len() as u32;
        }
        return Ok(Import { house, report });
    }
    #[cfg(feature = "import-roomplan")]
    {
        let rp = roomplan::RoomPlanImporter;
        if rp.extensions().contains(&ext.as_str()) {
            return rp.import(bytes);
        }
    }
    #[cfg(feature = "import-sh3d")]
    {
        let sh3d = sh3d::Sh3dImporter::default();
        if sh3d.extensions().contains(&ext.as_str()) {
            return sh3d.import(bytes);
        }
    }
    Err(ImportError::Unsupported(ext))
}

#[cfg(test)]
mod bytes_tests {
    use super::*;

    const MINIMAL: &str = include_str!("../../../../examples/houses/minimal.ron");

    /// 1.0.2: the web panel imports from bytes too (it has no file system).
    #[test]
    fn imports_a_house_file_from_bytes() {
        let i = import_bytes("house.ron", MINIMAL.as_bytes()).unwrap();
        assert_eq!(i.report.floors, 1);
        assert!(i.report.rooms >= 1);
        assert!(matches!(
            import_bytes("broken.RON", b"(floors: ["),
            Err(ImportError::Invalid(_))
        ));
        assert!(matches!(
            import_bytes("notes.txt", b"x"),
            Err(ImportError::Unsupported(_))
        ));
        #[cfg(not(feature = "import-sh3d"))]
        assert!(matches!(
            import_bytes("plan.sh3", b"PK"),
            Err(ImportError::Unsupported(_))
        ));
    }
}
