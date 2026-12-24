//! Limits and fits: ISO 286 classes from Tables 1 to 5 of the standard, ANSI B4.1 classes from the data folder.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::tables::{GRADES, HOLE_J, LETTERS, NONE, RANGES, SHAFT, SHAFT_J, STEPPED, STEPS};
use crate::value::{g, general, quoted};
use crate::{DataFolder, Error, Map, Result};

const INCH_CLASSES: &str = "Classes are RC1-RC9, LC1-LC11, LT1-LT6, LN1-LN3 and FN1-FN5.";

static INCH_FIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(RC|LC|LT|LN|FN)\s*(\d+)\s*[-/ ]?\s*(hole|shaft|h|s)?$").expect("fixed pattern"));

/// An ANSI B4.1 class as written: its name in capitals, its number, and which part was said ('hole', 'shaft', 'h', 's').
pub(super) fn inch_class(fit: &str) -> Option<(String, String, String)> {
    let m = INCH_FIT.captures(fit)?;
    let part = |n: usize| m.get(n).map_or("", |p| p.as_str());
    Some((part(1).to_uppercase(), part(2).into(), part(3).to_lowercase()))
}

/// Limits of an ANSI B4.1 class at one size. Upper before lower.
#[derive(Debug, Clone, PartialEq)]
pub struct InchFit {
    pub class: String,
    /// The size range of the row, inches: over, up to and including.
    pub range_in: [f64; 2],
    /// Deviations in mm.
    pub hole: [f64; 2],
    pub shaft: [f64; 2],
    /// The same as tabulated, in thousandths of an inch.
    pub hole_thousandths: [f64; 2],
    pub shaft_thousandths: [f64; 2],
    /// Clearance, negative for interference, in thousandths of an inch.
    pub loosest: f64,
    pub tightest: f64,
}

/// The tables of fits. Read once from the data folder and handed to whatever works out a tolerance.
#[derive(Debug, Clone)]
pub struct Fits {
    inch: Map,
}

impl Fits {
    pub fn load(data: &DataFolder) -> Result<Fits> {
        let bad = |why: &str| Error(format!("The table of inch fits {} cannot be used: {why}. Install Dimension again.", data.join("b41.json").display()));
        let mut table: Value = serde_json::from_str(&data.text("b41.json")?).map_err(|e| bad(&e.to_string()))?;
        match table.get_mut("classes").map(Value::take) {
            Some(Value::Object(inch)) => Ok(Fits { inch }),
            _ => Err(bad("it has no classes")),
        }
    }

    fn rows(&self, class: &str) -> Option<Vec<[f64; 8]>> {
        let row = |r: &Value| -> Option<[f64; 8]> { r.as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()?.try_into().ok() };
        self.inch.get(class)?.as_array()?.iter().map(row).collect()
    }

    /// Limits of an ANSI B4.1 class (RC1 ... FN5) for a size.
    pub fn inch_fit(&self, size_mm: f64, name: &str) -> Result<InchFit> {
        let Some((letters, number, _)) = inch_class(name.trim()) else {
            return Err(Error(format!("{} is not an ANSI B4.1 class. {INCH_CLASSES}", quoted(name))));
        };
        let class = letters.clone() + &number;
        let rows = self.rows(&class).filter(|r| !r.is_empty()).ok_or_else(|| Error(format!("There is no class {class} in ANSI B4.1. {INCH_CLASSES}")))?;
        let size_in = size_mm / 25.4;
        let Some(r) = rows.iter().find(|r| r[0] < size_in && size_in <= r[1] + 1e-9) else {
            let (from, to) = (rows[0][0], rows[rows.len() - 1][1]);
            return Err(Error(format!("Class {class} is not tabulated for a size of {} in ({} mm). Its table runs from over {} to {} in.", general(size_in, 4), g(size_mm), g(from), g(to))));
        };
        let mm = |thousandths: f64| thousandths * 0.0254;
        // The last two columns are clearances for running and locational fits, interferences for the others.
        let (loosest, tightest) = if matches!(letters.as_str(), "RC" | "LC" | "LT") { (r[7], r[6]) } else { (-r[6], -r[7]) };
        Ok(InchFit { class, range_in: [r[0], r[1]], hole: [mm(r[2]), mm(r[3])], shaft: [mm(r[4]), mm(r[5])], hole_thousandths: [r[2], r[3]], shaft_thousandths: [r[4], r[5]], loosest, tightest })
    }

    /// Upper and lower deviation in mm for an ISO 286 class such as H7, g6, k6 or JS9, or an ANSI B4.1 class such as
    /// 'RC4 shaft'.
    pub fn deviations(&self, size_mm: f64, fit: &str) -> Result<(f64, f64)> {
        let fit = fit.trim();
        if let Some((letters, number, part)) = inch_class(fit) {
            let limits = match part.chars().next() {
                None => return Err(Error(format!("Say which part the dimension is on: '{letters}{number} hole' or '{letters}{number} shaft'."))),
                Some('h') => self.inch_fit(size_mm, fit)?.hole,
                Some(_) => self.inch_fit(size_mm, fit)?.shaft,
            };
            return Ok((limits[0], limits[1]));
        }
        let (upper, lower) = iso_micrometres(size_mm, fit)?;
        Ok((upper / 1000.0, lower / 1000.0))
    }
}

/// The fundamental deviation of a shaft letter.
fn fundamental(key: &str, size_mm: f64, index: usize) -> Result<f64> {
    let value = if let Some((_, row)) = STEPPED.iter().find(|(k, _)| *k == key) {
        row[STEPS.iter().position(|limit| size_mm <= *limit).unwrap_or(STEPS.len() - 1)]
    } else {
        SHAFT.iter().find(|(k, _)| *k == key).map_or(NONE, |(_, row)| row[index])
    };
    if value == NONE { Err(Error(format!("Fit letter {} is not defined for a size of {} mm.", quoted(key), g(size_mm)))) } else { Ok(f64::from(value)) }
}

fn iso_micrometres(size_mm: f64, fit: &str) -> Result<(f64, f64)> {
    let refuse = |text: String| Err(Error(text));
    let letters = fit.trim_end_matches(|c: char| c.is_ascii_digit());
    let grade_text = &fit[letters.len()..];
    if letters.is_empty() || grade_text.is_empty() {
        return refuse(format!("{} is not a fit class. Write a letter and a grade, such as H7, g6, k6 or JS9.", quoted(fit)));
    }
    if grade_text.starts_with('0') {
        return refuse(format!("{}: grades run from 1 to 18 (IT01 and IT0 are not offered).", quoted(fit)));
    }
    let Some(grade) = grade_text.parse::<usize>().ok().filter(|g| *g <= 18) else {
        return refuse(format!("Fit grade IT{grade_text} is not supported. Use grades 1 to 18."));
    };
    if !(size_mm > 0.0 && size_mm <= 3150.0) {
        return refuse("Fit classes are tabulated for sizes up to 3 150 mm.".into());
    }
    let key = letters.to_lowercase();
    let hole = letters.chars().any(char::is_uppercase) && !letters.chars().any(char::is_lowercase);
    if !LETTERS.contains(&key.as_str()) || (letters != letters.to_uppercase() && letters != key) {
        return refuse(format!("Fit letter {} is not a fit letter. Shafts: {}. Holes: the same in capitals.", quoted(letters), LETTERS.join(" ")));
    }
    let key = key.as_str();
    if matches!(key, "a" | "b") && size_mm <= 1.0 {
        return refuse("Fit letters a and b are not used for sizes of 1 mm and under.".into());
    }
    let index = RANGES.iter().position(|limit| size_mm <= *limit).unwrap_or(RANGES.len() - 1);
    let it = GRADES[grade - 1][index];
    if key == "js" {
        return Ok((it / 2.0, -it / 2.0));
    }
    if key == "j" {
        let table: &[(usize, [i32; 13])] = if hole { &HOLE_J } else { &SHAFT_J };
        let value = table.iter().find(|(g, _)| *g == grade).and_then(|(_, row)| row.get(index)).copied().unwrap_or(NONE);
        if value == NONE {
            let given = if hole { "J is given for grades 6 to 8" } else { "j is given for grades 5 to 7, and 8 up to 3 mm" };
            return refuse(format!("Class {fit} is not defined for a size of {} mm. {given}.", g(size_mm)));
        }
        let value = f64::from(value);
        return Ok(if hole { (value, value - it) } else { (value + it, value) });
    }
    let base = fundamental(key, size_mm, index)?;
    if matches!(key, "a" | "b" | "c" | "cd" | "d" | "e" | "ef" | "f" | "fg" | "g" | "h") {
        return Ok(if hole { (-base + it, -base) } else { (base, base - it) });
    }
    if !hole {
        let ei = if key == "k" && !(4..=7).contains(&grade) { 0.0 } else { base };
        return Ok((ei + it, ei));
    }
    // The delta of Table 3: the difference to the next finer grade, for grades 3 to 8 above 3 mm.
    let delta = if (3..=8).contains(&grade) && size_mm > 3.0 && size_mm <= 500.0 { it - GRADES[grade - 2][index] } else { 0.0 };
    let upper = match key {
        "k" if size_mm > 500.0 => 0.0,
        "k" if grade > 8 && size_mm > 3.0 => return refuse(format!("Class {fit} is not defined: K is given up to grade 8 for sizes over 3 mm.")),
        "k" if grade > 8 => 0.0,
        "m" if grade == 6 && size_mm > 250.0 && size_mm <= 315.0 => -9.0, // the special case noted under Table 2
        "n" if grade > 8 && size_mm <= 3.0 => -4.0,
        "n" if grade > 8 && size_mm <= 500.0 => 0.0,
        "k" | "m" | "n" => -base + delta,
        _ => -base + if grade <= 7 { delta } else { 0.0 }, // P to ZC
    };
    Ok((upper, upper - it))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits() -> Fits {
        Fits::load(&DataFolder::find().unwrap()).unwrap()
    }

    #[test]
    fn fits_match_the_iso_286_tables() {
        let f = fits();
        for (name, size, upper, lower) in [
            ("H7", 25.0, 21.0, 0.0), ("K7", 25.0, 6.0, -15.0), ("M7", 25.0, 0.0, -21.0), ("N7", 25.0, -7.0, -28.0), ("P7", 25.0, -14.0, -35.0),
            ("N9", 25.0, 0.0, -52.0), ("P9", 25.0, -22.0, -74.0), ("M6", 280.0, -9.0, -41.0), ("J7", 25.0, 12.0, -9.0), ("j6", 25.0, 9.0, -4.0),
            ("k6", 25.0, 15.0, 2.0), ("k8", 25.0, 33.0, 0.0), ("K7", 2.0, 0.0, -10.0), ("N7", 2.0, -4.0, -14.0), ("P7", 2.0, -6.0, -16.0),
            ("za6", 100.0, 357.0, 335.0), ("zc7", 450.0, 2463.0, 2400.0), ("ef6", 8.0, -18.0, -27.0), ("R7", 60.0, -30.0, -60.0), ("h1", 25.0, 0.0, -1.5),
            ("a11", 130.0, -460.0, -710.0), ("b12", 300.0, -540.0, -1060.0), ("c11", 40.0, -120.0, -280.0), ("y6", 20.0, 76.0, 63.0), ("x8", 500.0, 917.0, 820.0),
            ("h18", 500.0, 0.0, -9700.0), ("H7", 600.0, 70.0, 0.0), ("g6", 600.0, -22.0, -66.0), ("p6", 1100.0, 186.0, 120.0), ("u7", 2400.0, 2675.0, 2500.0),
            ("N7", 550.0, -44.0, -114.0), ("K7", 700.0, 0.0, -80.0), ("JS9", 42.0, 31.0, -31.0),
        ] {
            assert_eq!(f.deviations(size, name).unwrap(), (upper / 1000.0, lower / 1000.0), "{name} {size}");
        }
        for (bad, size) in [("K9", 25.0), ("j8", 25.0), ("J9", 25.0), ("a11", 1.0), ("v6", 12.0), ("W7", 25.0), ("t6", 10.0), ("H01", 20.0), ("a11", 600.0), ("H7", 4000.0), ("Q99", 20.0), ("", 20.0)] {
            assert!(f.deviations(size, bad).is_err(), "{bad} {size}");
        }
    }

    #[test]
    fn inch_fits() {
        let f = fits();
        let rc4 = f.inch_fit(25.4, "RC4").unwrap();
        assert_eq!((rc4.hole_thousandths, rc4.shaft_thousandths, rc4.loosest, rc4.tightest), ([1.2, 0.0], [-0.8, -1.6], 2.8, 0.8));
        assert_eq!(f.inch_fit(50.8, "FN2").unwrap().shaft_thousandths, [2.7, 2.0]);
        assert_eq!(f.inch_fit(2.54, "LN1").unwrap().shaft_thousandths, [0.45, 0.25]);
        assert_eq!(f.inch_fit(60.0, "LC6").unwrap().shaft_thousandths, [-1.2, -3.0]);
        let (up, low) = f.deviations(25.4, "RC4 shaft").unwrap();
        assert!((up + 0.02032).abs() < 1e-9 && (low + 0.04064).abs() < 1e-9);
        assert!(f.deviations(25.4, "RC4").unwrap_err().0.starts_with("Say which part the dimension is on: 'RC4 hole'"));
        assert!(f.inch_fit(600.0, "RC4").is_err());
    }
}
