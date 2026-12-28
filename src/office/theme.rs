//! Fonts and colors of the theme of a Word document, and the colors written in
//! its drawings.

use std::collections::HashMap;

use anyhow::Result;
use roxmltree::Node;

use super::model::Fill;
use super::package::{Package, MAX_STOPS};
use super::xml::{attr, child, find, font_name, hex, number};

#[derive(Default)]
pub struct Theme {
    pub major: Option<String>,
    pub minor: Option<String>,
    pub colors: HashMap<String, String>,
}

impl Theme {
    pub fn read(package: &mut Package, xml: &str) -> Result<Theme> {
        let doc = package.parse(xml)?;
        let font = |kind| {
            find(doc.root(), kind)
                .and_then(|n| child(n, "latin"))
                .and_then(|n| attr(n, "typeface"))
                .and_then(font_name)
        };
        let mut colors = HashMap::new();
        if let Some(scheme) = find(doc.root(), "clrScheme") {
            for entry in scheme.children().filter(Node::is_element) {
                let value = entry
                    .first_element_child()
                    .and_then(|c| attr(c, "lastClr").or_else(|| attr(c, "val")));
                if let Some(color) = value.and_then(hex) {
                    colors.insert(entry.tag_name().name().to_string(), color);
                }
            }
        }
        Ok(Theme {
            major: font("majorFont"),
            minor: font("minorFont"),
            colors,
        })
    }

    /// Font of a drawing: `+mj-lt` and `+mn-lt` are those of the theme.
    pub fn typeface(&self, name: &str) -> Option<String> {
        match name {
            "+mj-lt" => self.major.clone(),
            "+mn-lt" => self.minor.clone(),
            _ if name.starts_with('+') => None,
            _ => font_name(name),
        }
    }

    pub fn fill(&self, node: Node) -> Option<Fill> {
        if let Some(solid) = child(node, "solidFill") {
            return self.color(solid).map(Fill::Color);
        }
        if let Some(pattern) = child(node, "pattFill") {
            let color = |name| child(pattern, name).and_then(|n| self.color(n));
            return color("fgClr").or_else(|| color("bgClr")).map(Fill::Color);
        }
        let gradient = child(node, "gradFill")?;
        let stops: Vec<(String, f64)> = child(gradient, "gsLst")?
            .children()
            .filter_map(|n| {
                Some((
                    self.color(n)?,
                    number(attr(n, "pos")).unwrap_or(0.0) / 100_000.0,
                ))
            })
            .take(MAX_STOPS)
            .collect();
        let angle = child(gradient, "lin")
            .and_then(|n| number(attr(n, "ang")))
            .unwrap_or(0.0);
        match stops.len() {
            0 => None,
            1 => Some(Fill::Color(stops[0].0.clone())),
            _ => Some(Fill::Gradient(angle / 60_000.0, stops)),
        }
    }

    /// Color held by a drawing element, with its lighter and darker variants.
    pub fn color(&self, node: Node) -> Option<String> {
        let color = node.children().find(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "scrgbClr" | "hslClr"
                )
        })?;
        let ([r, g, b], alpha) = self.color_value(color)?;
        let mut out = format!("#{r:02x}{g:02x}{b:02x}");
        if alpha < 1.0 {
            out.push_str(&format!("{:02x}", (alpha * 255.0) as u8));
        }
        Some(out)
    }

    /// Red, green and blue, then opacity from 0 to 1.
    pub fn color_value(&self, color: Node) -> Option<([u8; 3], f64)> {
        let value = attr(color, "val");
        let share = |key| number(attr(color, key)).map(|v| v / 100_000.0);
        let mut rgb = match color.tag_name().name() {
            "srgbClr" => channels(&hex(value?)?),
            "sysClr" => channels(&hex(attr(color, "lastClr")?)?),
            "prstClr" => channels(named(value?)?),
            "scrgbClr" => {
                // These shares are those of the light, not of the color.
                let linear = [share("r")?, share("g")?, share("b")?];
                linear.map(from_light)
            }
            "hslClr" => {
                let hue = number(attr(color, "hue"))? / 60_000.0;
                from_hsl([hue, share("sat")?, share("lum")?])
            }
            _ => {
                let key = match value? {
                    "tx1" => "dk1",
                    "tx2" => "dk2",
                    "bg1" => "lt1",
                    "bg2" => "lt2",
                    key => key,
                };
                channels(self.colors.get(key)?)
            }
        };
        let mut alpha = 1.0;
        for change in color.children().filter(Node::is_element) {
            let raw = number(attr(change, "val")).unwrap_or(100_000.0);
            let amount = raw / 100_000.0;
            let part = |i: usize, new: &dyn Fn(f64) -> f64| {
                let mut hsl = to_hsl(rgb);
                hsl[i] = new(hsl[i]);
                from_hsl(hsl)
            };
            match change.tag_name().name() {
                "alpha" => alpha = amount,
                "alphaOff" => alpha += amount,
                // Office mixes black and white as lights.
                "shade" => rgb = rgb.map(|c| from_light(light(c) * amount)),
                "tint" => rgb = rgb.map(|c| from_light(light(c) * amount + 1.0 - amount)),
                "hueOff" => rgb = part(0, &|h| h + raw / 60_000.0),
                "satMod" => rgb = part(1, &|s| s * amount),
                "satOff" => rgb = part(1, &|s| s + amount),
                "lumMod" => rgb = part(2, &|l| l * amount),
                "lumOff" => rgb = part(2, &|l| l + amount),
                _ => {}
            }
        }
        Some((rgb, alpha.clamp(0.0, 1.0)))
    }
}

/// Usual color names.
pub fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "white" => "#ffffff",
        "black" => "#000000",
        "red" => "#ff0000",
        "green" => "#008000",
        "blue" => "#0000ff",
        "yellow" => "#ffff00",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "gray" | "grey" => "#808080",
        "ltGray" | "lightGray" => "#d3d3d3",
        "dkGray" | "darkGray" => "#a9a9a9",
        "navy" => "#000080",
        "teal" => "#008080",
        "maroon" => "#800000",
        "silver" => "#c0c0c0",
        _ => return None,
    })
}

/// Channels of a `#rrggbb` color.
fn channels(color: &str) -> [u8; 3] {
    [1, 3, 5].map(|i| {
        let digits = color.get(i..i + 2).unwrap_or("0");
        u8::from_str_radix(digits, 16).unwrap_or(0)
    })
}

/// Light of a channel, from 0 to 1.
fn light(channel: u8) -> f64 {
    (f64::from(channel) / 255.0).powf(2.2)
}

fn from_light(light: f64) -> u8 {
    (light.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
}

/// Hue in degrees, then saturation and luminance from 0 to 1.
fn to_hsl(rgb: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

fn from_hsl([h, s, l]: [f64; 3]) -> [u8; 3] {
    let (h, s, l) = (
        h.rem_euclid(360.0) / 60.0,
        s.clamp(0.0, 1.0),
        l.clamp(0.0, 1.0),
    );
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let rgb = match h as u8 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    rgb.map(|v| ((v + m) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_take_their_changes() {
        let theme = Theme {
            colors: [("accent1".to_string(), "#4472c4".to_string())].into(),
            ..Default::default()
        };
        for (xml, expected) in [
            ("<schemeClr val='accent1'/>", Some("#4472c4")),
            ("<schemeClr val='none'/>", None),
            (
                "<srgbClr val='ff0000'><hueOff val='7200000'/></srgbClr>",
                Some("#00ff00"),
            ),
            (
                "<srgbClr val='ff0000'><alpha val='50000'/></srgbClr>",
                Some("#ff00007f"),
            ),
            (
                "<srgbClr val='000000'><alphaOff val='0'/><lumOff val='50000'/></srgbClr>",
                Some("#808080"),
            ),
            ("<scrgbClr r='100000' g='0' b='0'/>", Some("#ff0000")),
            (
                "<hslClr hue='14400000' sat='100000' lum='50000'/>",
                Some("#0000ff"),
            ),
            ("<prstClr val='navy'/>", Some("#000080")),
            // The usual outline of the shapes of Word 2010.
            (
                "<srgbClr val='4f81bd'><shade val='50000'/></srgbClr>",
                Some("#3a5e8a"),
            ),
            ("<srgbClr val='é00000'/>", None),
        ] {
            let xml = format!("<a>{xml}</a>");
            let doc = roxmltree::Document::parse(&xml).unwrap();
            assert_eq!(
                theme.color(doc.root_element()).as_deref(),
                expected,
                "{xml}"
            );
        }
    }
}
