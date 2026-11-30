//! The design system (phase 8, ADR 0040): tokens, colour helpers and, in later steps,
//! fonts, icons, motion, layout and the components every screen is built from. Screens
//! use `crate::ds::*` instead of their own sizes and colours.

pub mod color;
pub mod data;
pub mod gallery;
pub mod icon;
#[rustfmt::skip]
pub mod icons_gen;
pub mod layout;
pub mod motion;
pub mod nav;
pub mod surfaces;
pub mod text;
pub mod tokens;
pub mod widgets;

pub use tokens::{Density, MotionMode, PillColors, Radii, Tokens, TypeScale};

/// The tokens the last [`crate::style::apply`] stored, or the fallback.
pub fn tokens(ctx: &egui::Context) -> Tokens {
    crate::style::tokens(ctx)
}
