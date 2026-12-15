//! Read-only-source snapshot from Reimu Player. See docs/CORE_PROVENANCE.md.
pub mod album_theme;
pub mod audio;
pub mod error;
pub mod i18n;
pub mod logging;
pub mod music;
pub mod providers;
pub const BRAND: &str = "Reimu Player";
pub use audio::{AudioEngine, MockEngine, RodioEngine};
pub use error::{PlayerError, Result};
pub use music::*;
