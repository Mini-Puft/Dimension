//! Drafting standards: sizes on paper, number formatting, tolerances and fits.
//!
//! Two presets. ASME follows ASME Y14.5 / Y14.2 practice: text reads from the bottom of the sheet and sits in a break in
//! the dimension line. ISO follows ISO 129-1 / ISO 128: text sits above the dimension line and turns with it. Every size
//! below is millimetres on paper.

mod fits;
mod tables;
mod tolerance;

use dimension_geom::num::{round_nd, round0};
use serde_json::{Value, json};

pub use fits::{Fits, InchFit};
pub use tables::LETTERS as FIT_LETTERS;
pub use tolerance::{ToleranceText, check_tolerance, convert_tolerance, tolerance_fragments};

use crate::value::{Fault, repr, trim_zeros};
use crate::{Error, Map, Result};

/// A setting that is one of a few words.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $word:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$vdoc])* $variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The word a drawing file has for it.
            pub fn word(self) -> &'static str {
                match self { $($name::$variant => $word),+ }
            }

            pub fn from_word(word: &str) -> Option<Self> {
                match word { $($word => Some($name::$variant),)+ _ => None }
            }
        }
    };
}
pub(crate) use words;

words! { Standard { Asme = "ASME", Iso = "ISO" } }
words! {
    /// What is printed; the model is always in millimetres.
    Units { Mm = "mm", Inch = "inch" }
}
words! { TextMode {
    /// Horizontal text in a break of the dimension line.
    Inline = "inline",
    /// On the line, turned with it.
    Above = "above",
} }
words! { DecimalMarker { Point = ".", Comma = "," } }
words! {
    /// ISO 3098 on ISO drawings and single-stroke Gothic on ASME ones, or a face by name.
    LetteringChoice { Standard = "standard", Iso = "iso", Gothic = "gothic", Plain = "plain" }
}
words! {
    /// Ends of dimension lines: filled or open arrow, oblique stroke, or dot.
    Terminator { Filled = "filled", Open = "open", Oblique = "oblique", Dot = "dot" }
}
words! {
    /// 30.25° or 30°15′
    AngleFormat { Decimal = "decimal", Dms = "dms" }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub standard: Standard,
    pub units: Units,
    pub text_h: f64,
    pub arrow_len: f64,
    pub arrow_w: f64,
    /// Gap between the feature and the start of an extension line.
    pub ext_gap: f64,
    /// How far an extension line runs past the dimension line.
    pub ext_over: f64,
    /// Outline to the first dimension line.
    pub first_offset: f64,
    /// Between stacked dimension lines.
    pub stack_gap: f64,
    /// Visible outlines.
    pub thick: f64,
    /// Dimension, extension, hidden, centre and hatch lines.
    pub thin: f64,
    /// Clear space around dimension text.
    pub text_gap: f64,
    pub text_mode: TextMode,
    pub decimal_marker: DecimalMarker,
    /// None: show the model value exactly, up to 4 places.
    pub decimals: Option<u32>,
    /// Used when the value has no exact short decimal form.
    pub fallback_decimals: u32,
    pub angle_decimals: u32,
    /// Horizontal landing of a leader.
    pub shoulder: f64,
    pub leading_zero: bool,
    pub trailing_zeros: bool,
    pub hatch_spacing: f64,
    /// Height of stacked deviations relative to the text.
    pub tolerance_scale: f64,
    /// Dual dimensioning: the value in the other unit follows in square brackets.
    pub dual: bool,
    pub lettering: LetteringChoice,
    /// Decimal places of the bracketed value (default 3 for inch, 2 for mm).
    pub dual_decimals: Option<u32>,
    pub terminator: Terminator,
    pub angle_format: AngleFormat,
    /// Inch drawings: show common fractions to this denominator (8, 16, 32, 64); 0 for decimals.
    pub fraction: u32,
}

impl Default for Style {
    fn default() -> Self {
        Style::preset(Standard::Asme, Units::Mm)
    }
}

impl Style {
    /// A standard's own values.
    pub fn preset(standard: Standard, units: Units) -> Style {
        let asme = Style {
            standard,
            units,
            text_h: 3.0,
            arrow_len: 3.0,
            arrow_w: 1.0,
            ext_gap: 1.5,
            ext_over: 2.5,
            first_offset: 10.0,
            stack_gap: 7.0,
            thick: 0.6,
            thin: 0.3,
            text_gap: 1.0,
            text_mode: TextMode::Inline,
            decimal_marker: DecimalMarker::Point,
            decimals: None,
            fallback_decimals: if units == Units::Inch { 3 } else { 2 },
            angle_decimals: 1,
            shoulder: 4.0,
            leading_zero: !(units == Units::Inch && standard == Standard::Asme),
            trailing_zeros: units == Units::Inch,
            hatch_spacing: 3.0,
            tolerance_scale: 0.75,
            dual: false,
            lettering: LetteringChoice::Standard,
            dual_decimals: None,
            terminator: Terminator::Filled,
            angle_format: AngleFormat::Decimal,
            fraction: 0,
        };
        match standard {
            Standard::Asme => asme,
            Standard::Iso => Style { text_h: 3.5, arrow_len: 3.5, arrow_w: 0.95, ext_gap: 0.0, ext_over: 2.0, thick: 0.5, thin: 0.25, text_mode: TextMode::Above, decimal_marker: DecimalMarker::Comma, stack_gap: 8.0, ..asme },
        }
    }

    /// The style as a drawing file has it, every setting in its fixed order.
    pub fn to_map(&self) -> Map {
        let values = json!({
            "standard": self.standard.word(),
            "units": self.units.word(),
            "text_h": self.text_h,
            "arrow_len": self.arrow_len,
            "arrow_w": self.arrow_w,
            "ext_gap": self.ext_gap,
            "ext_over": self.ext_over,
            "first_offset": self.first_offset,
            "stack_gap": self.stack_gap,
            "thick": self.thick,
            "thin": self.thin,
            "text_gap": self.text_gap,
            "text_mode": self.text_mode.word(),
            "decimal_marker": self.decimal_marker.word(),
            "decimals": self.decimals,
            "fallback_decimals": self.fallback_decimals,
            "angle_decimals": self.angle_decimals,
            "shoulder": self.shoulder,
            "leading_zero": self.leading_zero,
            "trailing_zeros": self.trailing_zeros,
            "hatch_spacing": self.hatch_spacing,
            "tolerance_scale": self.tolerance_scale,
            "dual": self.dual,
            "lettering": self.lettering.word(),
            "dual_decimals": self.dual_decimals,
            "terminator": self.terminator.word(),
            "angle_format": self.angle_format.word(),
            "fraction": self.fraction,
        });
        match values {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    /// Sets one setting by its name, checked against the kind of value it holds. The standard and the units are not
    /// changed this way: they come with values of their own (see `make_style`).
    pub fn set(&mut self, key: &str, value: &Value) -> Result<()> {
        match key {
            "text_h" => self.text_h = measure(key, value, true)?,
            "arrow_len" => self.arrow_len = measure(key, value, true)?,
            "arrow_w" => self.arrow_w = measure(key, value, true)?,
            "ext_gap" => self.ext_gap = measure(key, value, false)?,
            "ext_over" => self.ext_over = measure(key, value, false)?,
            "first_offset" => self.first_offset = measure(key, value, true)?,
            "stack_gap" => self.stack_gap = measure(key, value, true)?,
            "thick" => self.thick = measure(key, value, true)?,
            "thin" => self.thin = measure(key, value, true)?,
            "text_gap" => self.text_gap = measure(key, value, false)?,
            "shoulder" => self.shoulder = measure(key, value, true)?,
            "hatch_spacing" => self.hatch_spacing = measure(key, value, true)?,
            "tolerance_scale" => self.tolerance_scale = measure(key, value, true)?,
            "leading_zero" => self.leading_zero = flag(key, value)?,
            "trailing_zeros" => self.trailing_zeros = flag(key, value)?,
            "dual" => self.dual = flag(key, value)?,
            "decimals" => self.decimals = Some(count(key, value)?),
            "dual_decimals" => self.dual_decimals = Some(count(key, value)?),
            "fallback_decimals" => self.fallback_decimals = count(key, value)?,
            "angle_decimals" => self.angle_decimals = count(key, value)?,
            "fraction" => self.fraction = count(key, value)?,
            "text_mode" => self.text_mode = choice(key, value, TextMode::ALL, TextMode::word)?,
            "decimal_marker" => self.decimal_marker = choice(key, value, DecimalMarker::ALL, DecimalMarker::word)?,
            "lettering" => self.lettering = choice(key, value, LetteringChoice::ALL, LetteringChoice::word)?,
            "terminator" => self.terminator = choice(key, value, Terminator::ALL, Terminator::word)?,
            "angle_format" => self.angle_format = choice(key, value, AngleFormat::ALL, AngleFormat::word)?,
            "standard" | "units" => {
                word_in(key, value)?;
            }
            _ => {
                let mut known: Vec<String> = self.to_map().into_iter().map(|(k, _)| k).collect();
                known.sort();
                return Err(Error(format!("Unknown style setting {}. Settings are: {}.", crate::value::quoted(key), known.join(", "))));
            }
        }
        Ok(())
    }

    fn shown(&self, value_mm: f64) -> f64 {
        if self.units == Units::Inch { value_mm / 25.4 } else { value_mm }
    }
}

fn measure(key: &str, value: &Value, positive: bool) -> Result<f64> {
    let number = value.as_f64().ok_or_else(|| Error(format!("{key} must be a number of millimetres; got {}.", repr(value))))?;
    if number < 0.0 || (positive && number == 0.0) {
        return Err(Error(format!("{key} must be {}; got {}.", if positive { "greater than zero" } else { "zero or more" }, repr(value))));
    }
    Ok(number)
}

fn flag(key: &str, value: &Value) -> Result<bool> {
    value.as_bool().ok_or_else(|| Error(format!("{key} is true or false; got {}.", repr(value))))
}

fn count(key: &str, value: &Value) -> Result<u32> {
    let whole = value.as_u64().filter(|n| *n <= 64).and_then(|n| u32::try_from(n).ok());
    whole.ok_or_else(|| Error(format!("{key} must be a whole number from 0 to 64; got {}.", repr(value))))
}

fn word_in<'v>(key: &str, value: &'v Value) -> Result<&'v str> {
    value.as_str().ok_or_else(|| Error(format!("{key} must be text; got {}.", repr(value))))
}

fn choice<T: Copy>(key: &str, value: &Value, all: &[T], word: impl Fn(T) -> &'static str) -> Result<T> {
    let given = word_in(key, value)?;
    all.iter().copied().find(|c| word(*c) == given).ok_or_else(|| {
        let mut words: Vec<_> = all.iter().map(|c| word(*c)).collect();
        words.sort_unstable();
        Error(format!("{key} is one of: {}; got {}.", words.join(", "), repr(value)))
    })
}

/// A standard's style with some settings changed. A setting given as null is left as it is.
pub fn make_style(standard: &str, units: &str, overrides: &Map) -> Result<Style> {
    let standard = Standard::from_word(&standard.to_uppercase()).ok_or_else(|| Error::new("The standard must be ASME or ISO."))?;
    let units = match units.to_lowercase().as_str() {
        "in" | "inches" | "inch" => Units::Inch,
        "millimeter" | "millimetre" | "mm" => Units::Mm,
        _ => return Err(Error::new("Units must be mm or inch.")),
    };
    let mut style = Style::preset(standard, units);
    for (key, value) in overrides {
        // A name that is none is refused even without a value.
        if !value.is_null() || !style.to_map().contains_key(key) {
            style.set(key, value)?;
        }
    }
    Ok(style)
}

/// The style a drawing file holds. A setting no drawing can be made with is passed over: the standard's own stands.
pub fn style_from_value(data: Option<&Value>) -> std::result::Result<Style, Fault> {
    let empty = Map::new();
    let data = match data {
        Some(v) if crate::value::truthy(v) => v.as_object().ok_or(Fault::Shape)?,
        _ => &empty,
    };
    let word = |key: &str, otherwise: &'static str| match data.get(key) {
        None => Ok(otherwise.to_string()),
        Some(v) => v.as_str().map(str::to_string).ok_or(Fault::Shape),
    };
    let mut style = make_style(&word("standard", "ASME")?, &word("units", "mm")?, &Map::new())?;
    for (key, value) in data {
        if value.is_null() {
            match key.as_str() {
                "decimals" => style.decimals = None,
                "dual_decimals" => style.dual_decimals = None,
                _ => {}
            }
        } else {
            let _ = style.set(key, value);
        }
    }
    Ok(style)
}

// ---- numbers -------------------------------------------------------------------

/// The fewest decimal places, from `lo` to `hi`, that show the value exactly.
fn exact_decimals(value: f64, lo: u32, hi: u32) -> Option<u32> {
    (lo..=hi).find(|d| (round_nd(value, *d as i32) - value).abs() < 1e-6)
}

/// How many decimal places a length needs so no precision is rounded away.
pub fn value_decimals(value_mm: f64, style: &Style, decimals: Option<u32>) -> u32 {
    decimals.or(style.decimals).unwrap_or_else(|| {
        let found = match style.units {
            Units::Inch => exact_decimals(value_mm / 25.4, 2, 4),
            Units::Mm => exact_decimals(value_mm, 0, 4),
        };
        found.unwrap_or(style.fallback_decimals)
    })
}

/// A number already in display units. `keep_zeros` None: as the style has it. `sign`: a plus is written too.
pub fn fmt_number(value: f64, decimals: u32, style: &Style, keep_zeros: Option<bool>, sign: bool) -> String {
    let rounded = round_nd(value, decimals as i32);
    let mut text = format!("{:.*}", decimals as usize, rounded.abs());
    if !keep_zeros.unwrap_or(style.trailing_zeros) && text.contains('.') {
        text = trim_zeros(&text).to_string();
    }
    if !style.leading_zero && text.starts_with("0.") {
        text.remove(0);
    }
    let front = if rounded < 0.0 { "-" } else if sign { "+" } else { "" };
    format!("{front}{}", text.replace('.', style.decimal_marker.word()))
}

/// Inches as a whole number and a common fraction: 1 1/4, 3/8, 2.
pub fn fmt_fraction(value_in: f64, denominator: u32) -> String {
    let denominator = i64::from(denominator);
    let ticks = round0(value_in.abs() * denominator as f64) as i64;
    let (whole, part) = (ticks / denominator, ticks % denominator);
    let sign = if value_in < 0.0 && ticks != 0 { "-" } else { "" };
    if part == 0 {
        return format!("{sign}{whole}");
    }
    let (mut k, mut rest) = (part, denominator);
    while rest != 0 {
        (k, rest) = (rest, k % rest);
    }
    let fraction = format!("{}/{}", part / k, denominator / k);
    if whole != 0 { format!("{sign}{whole} {fraction}") } else { format!("{sign}{fraction}") }
}

/// The value in the drawing's other unit, in square brackets, for dual dimensioning.
pub fn fmt_dual(value_mm: f64, style: &Style) -> String {
    let (units, usual) = if style.units == Units::Inch { (Units::Mm, 2) } else { (Units::Inch, 3) };
    let other = Style { decimal_marker: style.decimal_marker, ..Style::preset(style.standard, units) };
    format!("[{}]", fmt_length(value_mm, &other, Some(style.dual_decimals.unwrap_or(usual)), Some(units == Units::Inch)))
}

pub fn fmt_length(value_mm: f64, style: &Style, decimals: Option<u32>, keep_zeros: Option<bool>) -> String {
    if style.units == Units::Inch && style.fraction > 0 && decimals.is_none() {
        let inches = value_mm / 25.4;
        let steps = f64::from(style.fraction);
        // A common fraction only where the size IS that fraction: a .201 drill is not 3/16.
        if (inches - round0(inches * steps) / steps).abs() < 0.0006 {
            return fmt_fraction(inches, style.fraction);
        }
    }
    fmt_number(style.shown(value_mm), value_decimals(value_mm, style, decimals), style, keep_zeros, false)
}

pub fn fmt_angle(degrees: f64, style: &Style, decimals: Option<u32>) -> String {
    if style.angle_format == AngleFormat::Dms {
        let total = round0(degrees.abs() * 3600.0) as i64;
        let (d, m, s) = (total / 3600, total % 3600 / 60, total % 60);
        let mut text = format!("{}{d}°", if degrees < 0.0 && total != 0 { "-" } else { "" });
        if m != 0 || s != 0 {
            text += &format!("{m}′");
        }
        if s != 0 {
            text += &format!("{s}″");
        }
        return text;
    }
    let places = decimals.or_else(|| exact_decimals(degrees, 0, 2)).unwrap_or(style.angle_decimals);
    let mut text = format!("{:.*}", places as usize, round_nd(degrees, places as i32));
    // Places asked for by name are shown, trailing zeros and all.
    if text.contains('.') && decimals.is_none() {
        text = trim_zeros(&text).to_string();
    }
    text.replace('.', style.decimal_marker.word()) + "°"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(standard: &str, units: &str) -> Style {
        make_style(standard, units, &Map::new()).unwrap()
    }

    fn with(units: &str, settings: Value) -> Result<Style> {
        make_style("ASME", units, settings.as_object().unwrap())
    }

    #[test]
    fn lengths_keep_their_precision() {
        let mm = style("ASME", "mm");
        for (value, want) in [(6.35, "6.35"), (3.175, "3.175"), (12.0, "12"), (0.5, "0.5"), (100.0000001, "100"), (34.641016, "34.64"), (0.02, "0.02")] {
            assert_eq!(fmt_length(value, &mm, None, None), want);
        }
    }

    #[test]
    fn inch_and_iso_rules() {
        let inch = style("ASME", "inch");
        for (value, want) in [(12.7, ".50"), (25.4, "1.00"), (6.35, ".25")] {
            assert_eq!(fmt_length(value, &inch, None, None), want);
        }
        assert_eq!(fmt_length(6.35, &style("ISO", "mm"), None, None), "6,35");
        assert_eq!(fmt_angle(22.5, &Style::default(), None), "22.5°");
    }

    #[test]
    fn fractions_and_degrees_in_minutes() {
        assert_eq!(fmt_length(31.75, &with("inch", json!({"fraction": 16})).unwrap(), None, None), "1 1/4");
        let dms = with("mm", json!({"angle_format": "dms"})).unwrap();
        assert_eq!(fmt_angle(30.25, &dms, None), "30°15′");
        assert_eq!(fmt_angle(30.0, &dms, None), "30°");
    }

    #[test]
    fn a_setting_is_checked() {
        for (settings, want) in [
            (json!({"text_h": 0}), "text_h must be greater than zero; got 0."),
            (json!({"text_h": true}), "text_h must be a number of millimetres; got True."),
            (json!({"ext_gap": -1.0}), "ext_gap must be zero or more; got -1.0."),
            (json!({"decimals": 2.0}), "decimals must be a whole number from 0 to 64; got 2.0."),
            (json!({"lettering": "comic"}), "lettering is one of: gothic, iso, plain, standard; got 'comic'."),
            (json!({"dual": 1}), "dual is true or false; got 1."),
        ] {
            assert_eq!(with("mm", settings).unwrap_err().0, want);
        }
        assert!(with("mm", json!({"colour": null})).unwrap_err().0.starts_with("Unknown style setting 'colour'. Settings are: angle_decimals, "));
        assert_eq!(with("furlong", json!({})).unwrap_err().0, "Units must be mm or inch.");
    }

    #[test]
    fn a_file_with_bad_style_values_still_opens() {
        let got = style_from_value(Some(&json!({"text_h": "big", "hatch_spacing": -1, "decimal_marker": 5, "thick": 0.7}))).unwrap();
        assert_eq!((got.text_h, got.hatch_spacing, got.decimal_marker, got.thick), (3.0, 3.0, DecimalMarker::Point, 0.7));
    }
}
