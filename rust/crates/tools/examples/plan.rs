//! Compares `tidy` alone with laying every drawing out in both ways and keeping the better sheets.
//!
//!     plan [-v] [-k] OUT_FOLDER drawing.dsd [drawing.dsd ...]
//!
//! -v names what the check finds; -k keeps the places the drawing has (otherwise both start with every place forgotten).
use std::path::Path;
use std::time::Instant;

use dimension_document::{Document, Kit};
use dimension_review::{Severity, check};
use dimension_sheet::DataFolder;
use dimension_tools::both::lay_out;
use dimension_tools::looks::Looks;
use dimension_tools::plan::forget_places;
use dimension_tools::tidy::tidy;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

fn say(what: &str, doc: &mut Document, secs: f64, codes: bool) -> Fallible<()> {
    let found = check(doc, None).map_err(|e| e.0)?;
    let errors = found.iter().filter(|f| f.severity == Severity::Error).count();
    let mut each = vec![];
    for sheet in doc.drawing.sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>() {
        each.push((sheet.clone(), Looks::of(doc, &sheet).map_err(|e| e.0)?));
    }
    let sum = |of: fn(&Looks) -> f64| each.iter().map(|(_, l)| of(l)).sum::<f64>();
    println!("   {what:6} {errors:3} errors {:3} warnings {:4} crossings {:5.0} mm leaders {:5.0} mm over {:2} shifted, cost {:4.0}  {secs:5.1} s", found.len() - errors, sum(|l| l.crossings as f64), sum(|l| l.leaders), sum(|l| l.over), sum(|l| l.shifted as f64), sum(Looks::cost));
    if codes {
        each.iter().for_each(|(sheet, l)| println!("        {sheet}: {:.0}  {l:?}", l.cost()));
        found.iter().for_each(|f| println!("        {} {} {} {} {}", f.code, f.sheet, f.item.as_deref().unwrap_or(""), f.other_item.as_deref().unwrap_or(""), f.message.chars().take(130).collect::<String>()));
    }
    Ok(())
}

fn main() -> Fallible<()> {
    let kit = Kit::load(DataFolder::find()?, None)?;
    let mut args = std::env::args().skip(1).peekable();
    let codes = args.next_if(|a| a == "-v").is_some();
    let keep = args.next_if(|a| a == "-k").is_some();
    let out = args.next().ok_or("an output folder")?;
    for path in args {
        let name = Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        println!("== {name}");
        let mut doc = Document::new(kit.clone());
        doc.open(Path::new(&path)).map_err(|e| e.0)?;
        if !keep {
            forget_places(&mut doc);
        }
        let mut old = doc.scratch();
        let t = Instant::now();
        tidy(&mut old).map_err(|e| e.0)?;
        say("tidy", &mut old, t.elapsed().as_secs_f64(), codes)?;
        old.save(Some(&Path::new(&out).join(format!("{name} - tidy.dsd")))).map_err(|e| e.0)?;
        let t = Instant::now();
        let result = lay_out(&mut doc).map_err(|e| e.0)?;
        say("best", &mut doc, t.elapsed().as_secs_f64(), codes)?;
        println!("        planned together: {}", result.get("planned_together").map(ToString::to_string).unwrap_or_default());
        doc.save(Some(&Path::new(&out).join(format!("{name} - best.dsd")))).map_err(|e| e.0)?;
    }
    Ok(())
}
