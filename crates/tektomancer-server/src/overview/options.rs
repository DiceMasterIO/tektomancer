//! What a request may ask of an overview image: its style, the layers
//! painted over the terrain and a tile's encoding.

use crate::error::{ServerError, ServerResult};
use tektomancer::{MapStyle, OverviewLook};

/// Presentation of an overview render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    /// Natural atlas relief (default).
    Atlas,
    /// Categorical cartography.
    Classic,
    /// Atlas relief seen slightly obliquely (goal 24, opt-in).
    AtlasOblique,
}

impl Style {
    /// Parses `atlas`, `classic` or `atlas-oblique`.
    ///
    /// # Errors
    /// [`ServerError::BadRequest`] for other names.
    pub fn parse(name: &str) -> ServerResult<Self> {
        match name {
            "atlas" => Ok(Self::Atlas),
            "classic" => Ok(Self::Classic),
            "atlas-oblique" => Ok(Self::AtlasOblique),
            other => Err(ServerError::BadRequest(format!(
                "style must be atlas, classic or atlas-oblique, not {other:?}"
            ))),
        }
    }

    pub(super) const fn map_style(self) -> MapStyle {
        match self {
            Self::Atlas | Self::AtlasOblique => MapStyle::Atlas,
            Self::Classic => MapStyle::Classic,
        }
    }

    pub(super) const fn look(self) -> OverviewLook {
        OverviewLook {
            oblique: matches!(self, Self::AtlasOblique),
        }
    }
}

/// What is painted over the terrain of an overview render (`?overlay=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Overlay {
    /// The plain terrain (`none`).
    None,
    /// Land use, roads and settlements (`society`).
    Society,
    /// The society layer with ivory roads, realm edge bands and dash-dot
    /// borders (`political`; logic/16 §political-map).
    Political,
}

impl Overlay {
    /// Parses `none`, `society` or `political`.
    ///
    /// # Errors
    /// [`ServerError::BadRequest`] for other names.
    pub fn parse(name: &str) -> ServerResult<Self> {
        match name {
            "none" => Ok(Self::None),
            "society" => Ok(Self::Society),
            "political" => Ok(Self::Political),
            other => Err(ServerError::BadRequest(format!(
                "overlay must be society, political or none, not {other:?}"
            ))),
        }
    }

    pub(super) const fn mode(self) -> tektomancer_midzoom::export::SocietyMode {
        match self {
            Self::None => tektomancer_midzoom::export::SocietyMode::Off,
            Self::Society => tektomancer_midzoom::export::SocietyMode::On,
            Self::Political => tektomancer_midzoom::export::SocietyMode::Political,
        }
    }
}

/// Encoding of an overview tile (goal 68: WebP; PNG kept for compatibility).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TileFormat {
    /// RGBA PNG.
    Png,
    /// Lossless RGBA WebP.
    Webp,
}

impl TileFormat {
    /// Splits `{y}.png` or `{y}.webp` into the row text and the format.
    #[must_use]
    pub fn split(file: &str) -> Option<(&str, Self)> {
        file.strip_suffix(".png")
            .map(|y| (y, Self::Png))
            .or_else(|| file.strip_suffix(".webp").map(|y| (y, Self::Webp)))
    }

    /// The response `Content-Type`.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }
}
