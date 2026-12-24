//! Files cut short, with lost lines, wrong numbers and bad pointers: something may be missing from the shape, but the
//! reader must come back with an answer.
use dimension_iges::{LooseFaces, parse};

/// Numbers that look thrown but are the same each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn files() -> Vec<(String, Vec<u8>)> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let mut all: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    all.sort();
    all
}

fn try_both(text: &[u8]) {
    for loose in [LooseFaces::AsWritten, LooseFaces::Joined] {
        if let Err(e) = parse(text, loose) {
            assert!(["The text is not a whole IGES file.", "The file contains no solid."].contains(&e.0.as_str()), "{e:?}");
        }
    }
}

#[test]
fn cut_short() {
    for (_, text) in files() {
        for k in 0..25 {
            try_both(&text[..text.len() * k / 25]);
        }
    }
}

#[test]
fn lines_lost_or_twice() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for (_, text) in files() {
        let lines: Vec<&[u8]> = text.split_inclusive(|&b| b == b'\n').collect();
        for round in 0..30 {
            let mut some = lines.clone();
            for _ in 0..=round / 10 {
                let i = dice.below(some.len());
                if round % 2 == 0 {
                    some.remove(i);
                } else {
                    some.insert(i, some[dice.below(i + 1)]);
                }
            }
            try_both(&some.concat());
        }
    }
}

/// Other digits in the place of digits change counts, pointers, degrees and coordinates and leave the form whole.
#[test]
fn wrong_digits() {
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    for (_, text) in files() {
        let digits: Vec<usize> = (0..text.len()).filter(|&i| text[i].is_ascii_digit()).collect();
        for round in 0..60 {
            let mut changed = text.clone();
            for _ in 0..=round / 6 {
                changed[digits[dice.below(digits.len())]] = b'0' + dice.below(10) as u8;
            }
            try_both(&changed);
        }
    }
}

#[test]
fn any_letter_anywhere() {
    let mut dice = Dice(0x1234_5678_9abc_def1);
    for (_, text) in files() {
        for _ in 0..40 {
            let mut changed = text.clone();
            for _ in 0..4 {
                let i = dice.below(changed.len());
                changed[i] = b"-.,;HDE \n0\xff"[dice.below(11)];
            }
            try_both(&changed);
        }
    }
}
