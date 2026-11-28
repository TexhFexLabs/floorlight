//! Importers (ADR 0016, ADR 0027): other house formats into a [`House`]. Native only; each
//! format sits behind its own feature.

use std::collections::BTreeMap;
use std::fmt;

use crate::model::{House, HouseError};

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
            Self::Unsupported(ext) => write!(f, "no importer for `{ext}` files"),
            Self::TooLarge(why) => write!(f, "the file is too large to import: {why}"),
            Self::Invalid(e) => write!(f, "the imported house is invalid: {e}"),
        }
    }
}

impl std::error::Error for ImportError {}
