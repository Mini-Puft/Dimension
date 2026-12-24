//! Writes what was read from an IGES file as a STEP file: `steptext [--joined] file.igs out.step`.

use dimension_iges::LooseFaces;

fn main() {
    let mut words: Vec<String> = std::env::args().skip(1).collect();
    let loose = if words.first().is_some_and(|w| w == "--joined") { LooseFaces::Joined } else { LooseFaces::AsWritten };
    if loose == LooseFaces::Joined {
        words.remove(0);
    }
    let [from, to] = &words[..] else { return println!("usage: steptext [--joined] file.igs out.step") };
    match std::fs::read(from).ok().and_then(|t| dimension_iges::as_step(&t, loose)) {
        Some(text) => std::fs::write(to, text).expect("the STEP file could not be written"),
        None => println!("{from}: nothing could be read"),
    }
}
