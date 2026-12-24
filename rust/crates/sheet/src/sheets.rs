//! Paper sizes, borders and zone grids. Sizes are millimetres, origin at the lower left.

use dimension_geom::geom2d::{Box2, Pt};
use dimension_geom::num::round0;
use serde_json::{Value, json};

use crate::value::{Fault, float, truthy};
use crate::{Error, Map, Result};

/// Shorter side, longer side. Landscape swaps them.
pub const ANSI_PORTRAIT: [(&str, f64, f64); 5] = [("A", 215.9, 279.4), ("B", 279.4, 431.8), ("C", 431.8, 558.8), ("D", 558.8, 863.6), ("E", 863.6, 1117.6)];
pub const ISO_PORTRAIT: [(&str, f64, f64); 5] = [("A4", 210.0, 297.0), ("A3", 297.0, 420.0), ("A2", 420.0, 594.0), ("A1", 594.0, 841.0), ("A0", 841.0, 1189.0)];

/// The paper of a sheet. The words are kept as the file or the caller gave them; `size_mm` says whether they are usable.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetSpec {
    /// ANSI, ISO or CUSTOM.
    pub standard: String,
    pub size: String,
    /// landscape or portrait
    pub orientation: String,
    /// Width and height of a CUSTOM sheet, kept as given so the file does not change (300 stays 300).
    pub custom_width_mm: Value,
    pub custom_height_mm: Value,
}

impl Default for SheetSpec {
    fn default() -> Self {
        SheetSpec::new("ANSI", "B", "landscape")
    }
}

impl SheetSpec {
    pub fn new(standard: &str, size: &str, orientation: &str) -> Self {
        SheetSpec { standard: standard.into(), size: size.into(), orientation: orientation.into(), custom_width_mm: Value::Null, custom_height_mm: Value::Null }
    }

    pub fn custom(size: &str, orientation: &str, width_mm: f64, height_mm: f64) -> Self {
        SheetSpec { custom_width_mm: json!(width_mm), custom_height_mm: json!(height_mm), ..SheetSpec::new("CUSTOM", size, orientation) }
    }

    /// Width and height.
    pub fn size_mm(&self) -> Result<(f64, f64)> {
        self.sized().map_err(|fault| match fault {
            Fault::NotANumber(bad) => Error(format!("could not convert string to float: {bad}")),
            other => other.into(),
        })
    }

    fn sized(&self) -> std::result::Result<(f64, f64), Fault> {
        let listed = |table: &[(&str, f64, f64)]| {
            table.iter().find(|(name, ..)| *name == self.size).map(|(_, w, h)| (*w, *h)).ok_or_else(|| {
                let names: Vec<_> = table.iter().map(|(name, ..)| *name).collect();
                Fault::Said(format!("{} size must be one of {}.", self.standard, names.join(", ")))
            })
        };
        let (w, h) = match self.standard.as_str() {
            "CUSTOM" if !truthy(&self.custom_width_mm) || !truthy(&self.custom_height_mm) => return Err(Fault::Said("A custom sheet needs a width and a height.".into())),
            "CUSTOM" => (float(&self.custom_width_mm)?, float(&self.custom_height_mm)?),
            "ANSI" => listed(&ANSI_PORTRAIT)?,
            "ISO" => listed(&ISO_PORTRAIT)?,
            _ => return Err(Fault::Said("Sheet standard must be ANSI, ISO, or CUSTOM.".into())),
        };
        let (short, long) = if h < w { (h, w) } else { (w, h) };
        match self.orientation.as_str() {
            "landscape" => Ok((long, short)),
            "portrait" => Ok((short, long)),
            _ => Err(Fault::Said("Orientation must be portrait or landscape.".into())),
        }
    }

    pub fn label(&self) -> Result<String> {
        if self.standard == "CUSTOM" {
            let (w, h) = self.size_mm()?;
            return Ok(format!("CUSTOM {w:.0}x{h:.0}"));
        }
        Ok(format!("{} {}", self.standard, self.size))
    }

    pub(crate) fn to_map(&self) -> Map {
        let mut out = Map::new();
        for (key, word) in [("standard", &self.standard), ("size", &self.size), ("orientation", &self.orientation)] {
            out.insert(key.into(), json!(word));
        }
        if self.standard == "CUSTOM" {
            out.insert("width_mm".into(), self.custom_width_mm.clone());
            out.insert("height_mm".into(), self.custom_height_mm.clone());
        }
        out
    }
}

pub fn margin_mm(width: f64, height: f64) -> f64 {
    match width.max(height) {
        longest if longest >= 800.0 => 16.0,
        longest if longest >= 500.0 => 12.0,
        longest if longest < 240.0 => 8.0,
        _ => 10.0,
    }
}

/// How many zones across and up a sheet with this much room inside its border has.
pub fn zone_counts(inner_w: f64, inner_h: f64) -> (usize, usize) {
    const TARGET: f64 = 60.0;
    let zones = |room: f64, most: f64| round0(room / TARGET).clamp(2.0, most) as usize;
    (zones(inner_w, 24.0), zones(inner_h, 16.0))
}

/// The first `n` row letters. I and O are left out, same as on many shop grids.
pub fn letters(n: usize) -> Vec<char> {
    "ABCDEFGHJKLMNPQRSTUVWXYZ".chars().take(n).collect()
}

/// A zone's number or letter, centred on a point in the margin band.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneLabel {
    pub text: String,
    pub x: f64,
    pub y: f64,
}

pub fn zone_labels(width: f64, height: f64, margin: f64) -> Vec<ZoneLabel> {
    let (inner_w, inner_h) = (width - 2.0 * margin, height - 2.0 * margin);
    let (nx, ny) = zone_counts(inner_w, inner_h);
    let mut labels = Vec::new();
    let mut both = |text: String, a: Pt, b: Pt| labels.extend([a, b].map(|p| ZoneLabel { text: text.clone(), x: p[0], y: p[1] }));
    for i in 0..nx {
        let x = margin + (i as f64 + 0.5) * inner_w / nx as f64;
        both((i + 1).to_string(), [x, height - margin / 2.0], [x, margin / 2.0]);
    }
    for (i, letter) in letters(ny).into_iter().enumerate() {
        // The first letter is the top row.
        let y = height - margin - (i as f64 + 0.5) * inner_h / ny as f64;
        both(letter.to_string(), [margin / 2.0, y], [width - margin / 2.0, y]);
    }
    labels
}

pub fn border_rect(width: f64, height: f64, margin: f64) -> Box2 {
    [margin, margin, width - margin, height - margin]
}

/// Tick marks at each zone line, drawn outward into the margin so they never touch the drawing.
pub fn zone_divisions(width: f64, height: f64, margin: f64) -> Vec<(Pt, Pt)> {
    let (inner_w, inner_h) = (width - 2.0 * margin, height - 2.0 * margin);
    let (nx, ny) = zone_counts(inner_w, inner_h);
    let tick = (margin * 0.45).min(3.0);
    let mut ticks = Vec::new();
    for i in 1..nx {
        let x = margin + i as f64 * inner_w / nx as f64;
        ticks.push(([x, margin], [x, margin - tick]));
        ticks.push(([x, height - margin], [x, height - margin + tick]));
    }
    for i in 1..ny {
        let y = margin + i as f64 * inner_h / ny as f64;
        ticks.push(([margin, y], [margin - tick, y]));
        ticks.push(([width - margin, y], [width - margin + tick, y]));
    }
    ticks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_refusals() {
        assert_eq!(SheetSpec::new("ISO", "A3", "landscape").size_mm(), Ok((420.0, 297.0)));
        assert_eq!(SheetSpec::new("ANSI", "D", "portrait").size_mm(), Ok((558.8, 863.6)));
        assert_eq!(SheetSpec::custom("X", "portrait", 300.0, 200.4).label(), Ok("CUSTOM 200x300".into()));
        for (spec, want) in [
            (SheetSpec::new("ISO", "B", "landscape"), "ISO size must be one of A4, A3, A2, A1, A0."),
            (SheetSpec::new("DIN", "A4", "landscape"), "Sheet standard must be ANSI, ISO, or CUSTOM."),
            (SheetSpec::new("ISO", "A4", "upside down"), "Orientation must be portrait or landscape."),
            (SheetSpec::new("CUSTOM", "", "landscape"), "A custom sheet needs a width and a height."),
        ] {
            assert_eq!(spec.size_mm().unwrap_err().0, want);
        }
    }

    #[test]
    fn ticks_stay_in_the_margin() {
        let (w, h) = (420.0, 297.0);
        let m = margin_mm(w, h);
        for (a, b) in zone_divisions(w, h, m) {
            let on_border = a[0] == m || a[1] == m || a[0] == w - m || a[1] == h - m;
            let outside = b[0] < m || b[1] < m || b[0] > w - m || b[1] > h - m;
            assert!(on_border && outside);
        }
    }
}
