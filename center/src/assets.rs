// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The bundled binary assets: the font families and the logo the views draw.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// Every asset path the app serves, so the source and the tests agree on them.
pub const FONT_PATHS: [&str; 6] = [
    "fonts/onest-regular.ttf",
    "fonts/onest-semibold.ttf",
    "fonts/onest-bold.ttf",
    "fonts/onest-extrabold.ttf",
    "fonts/jetbrains-mono-regular.ttf",
    "fonts/jetbrains-mono-bold.ttf"
];

/// The logo the mockup draws inline, split into three monochrome layers.
///
/// gpui paints every svg as a single tinted mask, so each colour of the
/// mockup's mark — the cream plate, the orange dot and curve, and the two
/// dark dots — carries its own layer and takes its colour from the style.
pub const LOGO_SVG_BASE: &str = concat!(
    "<svg width=\"34\" height=\"34\" viewBox=\"0 0 44 44\" aria-hidden=\"true\">",
    "<rect x=\"1.5\" y=\"1.5\" width=\"41\" height=\"41\" rx=\"12\" fill=\"black\"></rect>",
    "</svg>"
);

/// The accent layer: the leading dot and the curve that joins it to the
/// bottom dot.
pub const LOGO_SVG_ACCENT: &str = concat!(
    "<svg width=\"34\" height=\"34\" viewBox=\"0 0 44 44\" aria-hidden=\"true\">",
    "<circle cx=\"12\" cy=\"14\" r=\"4\" fill=\"black\"></circle>",
    "<path d=\"M12 14 C 12 26, 22 20, 22 31\" stroke=\"black\" stroke-width=\"2.5\" fill=\"none\"></path>",
    "</svg>"
);

/// The dark layer: the trailing dots.
pub const LOGO_SVG_DARK: &str = concat!(
    "<svg width=\"34\" height=\"34\" viewBox=\"0 0 44 44\" aria-hidden=\"true\">",
    "<circle cx=\"32\" cy=\"14\" r=\"4\" fill=\"black\"></circle>",
    "<circle cx=\"22\" cy=\"31\" r=\"4\" fill=\"black\"></circle>",
    "</svg>"
);

/// The assets compiled into the binary, served by path.
pub struct BundledAssets;

impl AssetSource for BundledAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: &[u8] = match path {
            "fonts/onest-regular.ttf" => include_bytes!("../assets/fonts/onest-regular.ttf"),
            "fonts/onest-semibold.ttf" => include_bytes!("../assets/fonts/onest-semibold.ttf"),
            "fonts/onest-bold.ttf" => include_bytes!("../assets/fonts/onest-bold.ttf"),
            "fonts/onest-extrabold.ttf" => include_bytes!("../assets/fonts/onest-extrabold.ttf"),
            "fonts/jetbrains-mono-regular.ttf" => {
                include_bytes!("../assets/fonts/jetbrains-mono-regular.ttf")
            }
            "fonts/jetbrains-mono-bold.ttf" => {
                include_bytes!("../assets/fonts/jetbrains-mono-bold.ttf")
            }
            _ => return Ok(None)
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// The source the application registers at startup.
#[must_use]
pub const fn asset_source() -> BundledAssets {
    BundledAssets
}

/// The font bytes every view's text may resolve against.
#[must_use]
pub fn font_bytes() -> Vec<Cow<'static, [u8]>> {
    FONT_PATHS
        .iter()
        .filter_map(|path| asset_source().load(path).ok().flatten())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_font_loads_through_the_source() {
        let bytes = BundledAssets
            .load("fonts/onest-regular.ttf")
            .expect("the source never fails")
            .expect("the font is bundled");
        assert!(!bytes.is_empty());
        assert_eq!(&bytes[..4], b"\x00\x01\x00\x00");
    }

    #[test]
    fn every_bundled_font_is_served() {
        for path in FONT_PATHS {
            assert!(
                BundledAssets
                    .load(path)
                    .expect("the source never fails")
                    .is_some(),
                "{path} is bundled"
            );
        }
    }

    #[test]
    fn an_unknown_path_names_no_bytes() {
        assert!(
            BundledAssets
                .load("fonts/nope.ttf")
                .expect("the source never fails")
                .is_none()
        );
    }

    #[test]
    fn the_logo_is_the_mockups_markup() {
        for layer in [LOGO_SVG_BASE, LOGO_SVG_ACCENT, LOGO_SVG_DARK] {
            assert!(layer.starts_with("<svg"));
            assert!(layer.contains("viewBox=\"0 0 44 44\""));
            assert!(layer.ends_with("</svg>"));
        }
    }
}
