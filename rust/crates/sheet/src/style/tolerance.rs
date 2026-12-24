//! Tolerances: the record a drawing keeps, its check, and how it is lettered.

use dimension_geom::num::round_nd;
use serde_json::{Value, json};

use super::fits::inch_class;
use super::{Fits, Standard, Style, Units, exact_decimals, fmt_length, fmt_number, value_decimals};
use crate::textblock::Fragment;
use crate::value::{Fault, float, g, repr, text};
use crate::{Error, Map, Result};

/// What stands round a toleranced value.
#[derive(Debug, Clone, Copy, Default)]
pub struct ToleranceText<'a> {
    pub prefix: &'a str,
    pub suffix: &'a str,
    /// Decimal places asked for by name; they are shown in full.
    pub decimals: Option<u32>,
}

/// Decimal places for tolerance values that are already in drawing units.
fn tol_decimals(values: &[f64], style: &Style) -> u32 {
    let fallback = if style.units == Units::Inch { 4 } else { 3 };
    values.iter().map(|v| exact_decimals(v.abs(), 0, 5).unwrap_or(fallback)).max().unwrap_or(0)
}

fn entry(tol: &Map, key: &str) -> std::result::Result<f64, Fault> {
    float(tol.get(key).ok_or_else(|| Fault::Missing(key.into()))?)
}

/// Fragments of a line of text for a toleranced length. `tol` is the stored record or None; its numbers are in the
/// drawing's own units, exactly as they will be printed.
pub fn tolerance_fragments(value_mm: f64, style: &Style, tol: Option<&Map>, around: ToleranceText, fits: &Fits) -> Result<Vec<Fragment>> {
    let none = Map::new();
    let tol = tol.unwrap_or(&none);
    let ToleranceText { prefix, suffix, decimals } = around;
    let inch = style.units == Units::Inch;
    let d_nom = value_decimals(value_mm, style, decimals);
    // The size alone, and to so many places.
    let nominal = || {
        if decimals.is_none() && style.fraction > 0 {
            fmt_length(value_mm, style, None, None)
        } else {
            fmt_length(value_mm, style, Some(d_nom), decimals.map(|_| true))
        }
    };
    let sized = |places: u32| fmt_length(value_mm, style, Some(places), Some(true));
    let single = |s: String| Ok(vec![Fragment::text(s)]);
    let end = |mut line: Vec<Fragment>| {
        if !suffix.is_empty() {
            line.push(Fragment::text(suffix));
        }
        Ok(line)
    };
    let limits = |upper: f64, lower: f64, places: u32, scale: f64| Fragment::Stack { upper: fmt_number(upper, places, style, Some(true), false), lower: fmt_number(lower, places, style, Some(true), false), scale };

    let given = tol.get("type").cloned().unwrap_or_else(|| json!("none"));
    match given.as_str() {
        Some("none" | "" | "basic") => single(format!("{prefix}{}{suffix}", nominal())),
        Some("reference") => single(format!("({prefix}{}{suffix})", nominal())),
        Some(kind @ ("min" | "max")) => {
            // ISO 129-1 writes max. and min.
            let word = if style.standard == Standard::Iso { format!("{kind}.") } else { kind.to_uppercase() };
            single(format!("{prefix}{} {word}{suffix}", nominal()))
        }
        Some("symmetric") => {
            let value = entry(tol, "value")?.abs();
            let d_tol = tol_decimals(&[value], style);
            if inch {
                let d = d_nom.max(d_tol);
                single(format!("{prefix}{} ±{}{suffix}", sized(d), fmt_number(value, d, style, Some(true), false)))
            } else {
                single(format!("{prefix}{} ±{}{suffix}", nominal(), fmt_number(value, d_tol, style, Some(false), false)))
            }
        }
        Some("fit") => {
            let fit = text(tol.get("fit").ok_or(Fault::Missing("fit".into()))?);
            let (mut upper, mut lower) = fits.deviations(value_mm, &fit)?;
            if inch {
                (upper, lower) = (round_nd(upper / 25.4, 4), round_nd(lower / 25.4, 4));
            }
            let show = tol.get("show").and_then(Value::as_str).unwrap_or("deviation");
            let d_tol = if inch { 4 } else { tol_decimals(&[upper, lower], style) };
            let d = d_nom.max(d_tol);
            // Inch practice: the size carries as many decimal places as its tolerance (ASME Y14.5, 5.3.2).
            let size = if inch && show != "symbol" && style.fraction == 0 { sized(d) } else { nominal() };
            let class = inch_class(fit.trim()).map_or(fit, |(letters, number, _)| letters + &number);
            let head = format!("{prefix}{size} {class}");
            let inner = match show {
                "symbol" => return single(head + suffix),
                "limits" => {
                    let shown = style.shown(value_mm);
                    limits(shown + upper, shown + lower, d, style.tolerance_scale)
                }
                _ => deviations(upper, lower, d_tol, style),
            };
            end(vec![Fragment::text(head + " ("), inner, Fragment::text(")")])
        }
        Some("deviation") => {
            let (a, b) = (entry(tol, "upper")?, entry(tol, "lower")?);
            let (upper, lower) = if a < b { (b, a) } else { (a, b) };
            let d_tol = tol_decimals(&[upper, lower], style);
            let d = d_nom.max(d_tol);
            let size = if inch { sized(d) } else { nominal() };
            end(vec![Fragment::text(format!("{prefix}{size} ")), deviations(upper, lower, if inch { d } else { d_tol }, style)])
        }
        Some("limits") => {
            let (a, b) = (entry(tol, "high")?, entry(tol, "low")?);
            let (upper, lower) = if a < b { (b, a) } else { (a, b) };
            let d = tol_decimals(&[upper, lower], style).max(if inch { 2 } else { 0 });
            let mut line = Vec::new();
            if !prefix.is_empty() {
                line.push(Fragment::text(prefix));
            }
            line.push(limits(upper, lower, d, 1.0));
            end(line)
        }
        _ => Err(Error(format!("Unknown tolerance type {}. Use symmetric, deviation, limits, fit, basic, reference, min or max.", repr(&given)))),
    }
}

/// The two deviations one above the other. A zero carries no sign in millimetres, the other one's opposite in inches.
fn deviations(upper: f64, lower: f64, decimals: u32, style: &Style) -> Fragment {
    let one = |value: f64, zero_sign: &str| {
        if round_nd(value, decimals as i32) != 0.0 {
            fmt_number(value, decimals, style, Some(true), true)
        } else if style.units == Units::Mm {
            "0".into()
        } else {
            zero_sign.to_string() + &fmt_number(0.0, decimals, style, Some(true), false)
        }
    };
    Fragment::Stack { upper: one(upper, "+"), lower: one(lower, "-"), scale: style.tolerance_scale }
}

/// The same tolerance after the drawing changed from one unit to the other (values are stored in the drawing's unit).
pub fn convert_tolerance(tol: &Map, to: Units) -> Result<Map> {
    if !matches!(tol.get("type").and_then(Value::as_str), Some("symmetric" | "deviation" | "limits")) {
        return Ok(tol.clone());
    }
    let (k, places) = if to == Units::Mm { (25.4, 2) } else { (1.0 / 25.4, 3) };
    let turn = |v: &Value| -> Result<f64> {
        let new = float(v)? * k;
        let shown = round_nd(new, places);
        // Finer than the usual places: keep two significant figures.
        Ok(if new != 0.0 && shown == 0.0 { round_nd(new, places.max(1 - new.abs().log10().floor() as i32)) } else { shown })
    };
    tol.iter().map(|(key, v)| Ok((key.clone(), if matches!(key.as_str(), "value" | "upper" | "lower" | "high" | "low") { json!(turn(v)?) } else { v.clone() }))).collect()
}

/// Checks a tolerance given to a tool and returns the record that is stored; None when there is none to store.
pub fn check_tolerance(tol: Option<&Map>, fits: &Fits) -> Result<Option<Map>> {
    let Some(tol) = tol.filter(|t| !t.is_empty()) else { return Ok(None) };
    let refuse = |text: String| Err(Error(text));
    let kind = tol.get("type").map(text).unwrap_or_default().to_lowercase();
    let need: &[&str] = match kind.as_str() {
        "symmetric" => &["value"],
        "deviation" => &["upper", "lower"],
        "limits" => &["high", "low"],
        "fit" => &["fit"],
        "basic" | "reference" | "min" | "max" | "none" => &[],
        _ => return refuse("Tolerance type must be one of: symmetric (value), deviation (upper, lower: signed, e.g. 0.2 and -0.1), limits (high, low: the two sizes), fit (fit, e.g. H7), basic, reference, min, max, none.".into()),
    };
    let missing: Vec<&str> = need.iter().copied().filter(|k| !tol.contains_key(*k)).collect();
    if !missing.is_empty() {
        return refuse(format!("A {kind} tolerance also needs: {}.", missing.join(", ")));
    }
    if kind == "none" {
        return Ok(None);
    }
    let mut out = Map::new();
    out.insert("type".into(), json!(kind));
    let mut numbers = Vec::new();
    for key in need {
        if *key == "fit" {
            out.insert("fit".into(), json!(text(&tol["fit"])));
            continue;
        }
        let number = float(&tol[*key]).map_err(|_| Error(format!("The tolerance's {key} must be a number; got {}.", repr(&tol[*key]))))?;
        if !number.is_finite() {
            return refuse(format!("The tolerance's {key} must be an ordinary number."));
        }
        out.insert((*key).into(), json!(number));
        numbers.push(number);
    }
    match (kind.as_str(), numbers.as_slice()) {
        ("symmetric", [value]) if *value <= 0.0 => return refuse("A symmetric tolerance is given as a positive value: 0.1 means ±0.1.".into()),
        ("deviation", [upper, lower]) if upper < lower => return refuse(format!("The upper deviation ({}) is below the lower one ({}). Give them the other way round.", g(*upper), g(*lower))),
        ("deviation", [upper, lower]) if upper == lower => return refuse("The upper and lower deviations are the same, which leaves no tolerance.".into()),
        ("limits", [high, low]) if high <= low => return refuse(format!("The high limit ({}) must be above the low limit ({}).", g(*high), g(*low))),
        _ => {}
    }
    if kind == "fit" {
        // Some classes exist only for certain sizes (t and above start over 24 mm, K9 stops at 3 mm): the class is
        // accepted when it exists at any size; the dimension's own size is checked when it is drawn.
        let class = text(&tol["fit"]);
        let tried: Vec<_> = [2.0, 20.0, 45.0, 150.0, 450.0].iter().map(|size| fits.deviations(*size, &class)).collect();
        if tried.iter().all(|t| t.is_err()) {
            tried.into_iter().next().transpose()?;
        }
        if let Some(show) = tol.get("show").filter(|s| matches!(s.as_str(), Some("symbol" | "deviation" | "limits"))) {
            out.insert("show".into(), show.clone());
        }
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataFolder;
    use crate::style::make_style;

    fn check(tol: Value) -> Result<Option<Map>> {
        check_tolerance(tol.as_object(), &Fits::load(&DataFolder::find().unwrap()).unwrap())
    }

    fn lettered(value: f64, units: &str, tol: Value, prefix: &str) -> Vec<Fragment> {
        let style = make_style("ASME", units, &Map::new()).unwrap();
        let fits = Fits::load(&DataFolder::find().unwrap()).unwrap();
        let tol = check(tol).unwrap();
        tolerance_fragments(value, &style, tol.as_ref(), ToleranceText { prefix, ..Default::default() }, &fits).unwrap()
    }

    fn stack(upper: &str, lower: &str, scale: f64) -> Fragment {
        Fragment::Stack { upper: upper.into(), lower: lower.into(), scale }
    }

    #[test]
    fn tolerances_are_lettered() {
        assert_eq!(lettered(25.0, "mm", json!({"type": "symmetric", "value": 0.02}), "⌀"), [Fragment::text("⌀25 ±0.02")]);
        assert_eq!(lettered(25.0, "mm", json!({"type": "deviation", "upper": 0.05, "lower": 0}), "")[1], stack("+0.05", "0", 0.75));
        assert_eq!(lettered(25.4, "inch", json!({"type": "symmetric", "value": 0.005}), ""), [Fragment::text("1.000 ±.005")]);
        assert_eq!(lettered(25.4, "inch", json!({"type": "deviation", "upper": 0.005, "lower": 0}), "")[1], stack("+.005", "-.000", 0.75));
        assert_eq!(lettered(25.0, "mm", json!({"type": "limits", "high": 25.05, "low": 24.95}), "")[0], stack("25.05", "24.95", 1.0));
    }

    #[test]
    fn a_tolerance_is_checked() {
        assert_eq!(check(json!({"type": "symmetric"})).unwrap_err().0, "A symmetric tolerance also needs: value.");
        assert!(check(json!({"type": "fit", "fit": "Q99"})).is_err());
        assert_eq!(check(json!({"type": "fit", "fit": "t6"})).unwrap().unwrap()["fit"], "t6", "exists at some sizes only");
        assert_eq!(check(json!({"type": "fit", "fit": "K9"})).unwrap().unwrap()["fit"], "K9");
        assert_eq!(check(json!({"type": "none"})).unwrap(), None);
    }

    #[test]
    fn a_tolerance_follows_a_change_of_unit() {
        let tol = json!({"type": "deviation", "upper": 0.001, "lower": -0.0001});
        let mm = convert_tolerance(tol.as_object().unwrap(), Units::Mm).unwrap();
        assert_eq!(Value::Object(mm), json!({"type": "deviation", "upper": 0.03, "lower": -0.0025}));
    }
}
