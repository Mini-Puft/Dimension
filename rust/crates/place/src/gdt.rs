//! Feature control frames as lines of text.

use dimension_sheet::textblock::{FrameLine, Indicator, Line, Merge};
use dimension_sheet::value::text;
use dimension_sheet::{Map, Value};

use crate::item::{group, groups, list, on, said, word};
use crate::pen::text_line;

pub const GDT_SYMBOLS: [(&str, &str); 14] = [
    ("straightness", "⏤"),
    ("flatness", "⏥"),
    ("circularity", "○"),
    ("cylindricity", "⌭"),
    ("profile_line", "⌒"),
    ("profile_surface", "⌓"),
    ("angularity", "∠"),
    ("perpendicularity", "⟂"),
    ("parallelism", "⫽"),
    ("position", "⌖"),
    ("concentricity", "◎"),
    ("symmetry", "⌯"),
    ("circular_runout", "↗"),
    ("total_runout", "⌰"),
];
pub const MODIFIERS: [(&str, &str); 14] = [
    ("M", "Ⓜ"),
    ("L", "Ⓛ"),
    ("P", "Ⓟ"),
    ("F", "Ⓕ"),
    ("U", "Ⓤ"),
    ("S", "Ⓢ"),
    ("T", "Ⓣ"),
    ("E", "Ⓔ"),
    ("I", "Ⓘ"),
    ("A", "Ⓐ"),
    ("ST", "\u{e001}"),
    ("CF", "\u{e002}"),
    ("TRANSLATION", "▷"),
    ("DYNAMIC", "△"),
];
/// Characteristics that mean nothing without a datum.
pub const NEEDS_DATUM: [&str; 8] = ["angularity", "perpendicularity", "parallelism", "position", "concentricity", "symmetry", "circular_runout", "total_runout"];
/// Characteristics that never take one.
pub const NO_DATUM: [&str; 4] = ["straightness", "flatness", "circularity", "cylindricity"];

fn look_up(table: &[(&str, &'static str)], word: &str) -> Option<&'static str> {
    table.iter().find(|(w, _)| *w == word).map(|(_, symbol)| *symbol)
}

/// The symbol of a characteristic; a question mark for one that is not known.
pub fn gdt_symbol(characteristic: &str) -> &'static str {
    look_up(&GDT_SYMBOLS, characteristic).unwrap_or("?")
}

/// The circled letter or sign of a modifier; the word itself for one that is not known.
fn modifier(word: &str) -> &str {
    look_up(&MODIFIERS, &word.to_uppercase()).unwrap_or(word)
}

/// The cells of one frame: symbol, tolerance with its modifiers, datums.
pub fn gdt_cells(item: &Map) -> Vec<String> {
    cells_of(item, &word(item, "characteristic", ""))
}

fn cells_of(item: &Map, characteristic: &str) -> Vec<String> {
    let mut tolerance = word(item, "tolerance", "");
    if on(item, "diameter_zone") {
        tolerance.insert(0, '⌀');
    }
    for m in list(item, "modifiers") {
        tolerance += " ";
        tolerance += modifier(&text(m));
    }
    let datum = |d: &Value| {
        let datum = text(d);
        match datum.split_once('(') {
            Some((letter, m)) => format!("{} {}", letter.trim(), modifier(m.trim_matches([')', ' ']))),
            None => datum,
        }
    };
    [gdt_symbol(characteristic).to_string(), tolerance].into_iter().chain(list(item, "datums").iter().map(datum)).collect()
}

/// The frame rows of a geometric tolerance: one, or two sharing the symbol for a composite frame.
pub fn gdt_frame_lines(item: &Map) -> Vec<Line> {
    let tiers: Vec<&Map> = match group(item, "lower") {
        Some(one) => vec![one],
        None => groups(item, "lower").collect(),
    };
    let indicators: Vec<(Indicator, Vec<String>)> = groups(item, "indicators")
        .filter_map(|i| {
            let kind = word(i, "type", "");
            let kind = Indicator::from_word(kind.split('_').next().unwrap_or(""))?;
            Some((kind, vec![gdt_symbol(&word(i, "symbol", "parallelism")).to_string(), word(i, "datum", "")]))
        })
        .collect();
    let mut rows = Vec::new();
    if let Some(count) = said(item, "count") {
        rows.push(text_line(format!("{count}x"))); // ISO 1101 6.2: the number of features, above the frame
    }
    rows.extend(said(item, "above").map(text_line));
    let last = tiers.len();
    rows.push(Line::Frame(FrameLine { cells: gdt_cells(item), merge: if last == 0 { Merge::None } else { Merge::Top }, indicators }));
    // A composite frame: every segment shares the one symbol cell.
    let characteristic = word(item, "characteristic", "");
    for (n, tier) in tiers.into_iter().enumerate() {
        let merge = if n + 1 == last { Merge::Bottom } else { Merge::Middle };
        rows.push(Line::Frame(FrameLine { cells: cells_of(tier, &characteristic), merge, indicators: Vec::new() }));
    }
    if let Some(letter) = said(item, "datum") {
        // This feature is also a datum: its letter hangs from the frame.
        rows.push(Line::Frame(FrameLine { cells: vec![letter], merge: Merge::Hang, indicators: Vec::new() }));
    }
    rows.extend(said(item, "note").map(text_line));
    if let [first, .., last] | [first @ last] = list(item, "between") {
        rows.push(text_line(format!("{} {} {}", text(first), if on(item, "from_to") { '→' } else { '↔' }, text(last))));
    }
    rows
}
