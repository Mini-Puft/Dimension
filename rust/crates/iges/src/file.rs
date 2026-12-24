//! The sections of an IGES file in fixed form: lines of 80 letters, the 73rd of which names the section.
//!
//! The reader is forgiving, as files in circulation are: missing line ends, empty lines, a missing start or global
//! section and wrong counts at the end do no harm. A file that ends in the middle of its entities is refused.

use rustc_hash::FxHashMap;

/// The number of an entity: that of its first line in the directory.
pub type Id = usize;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Left out: the reader is to take the usual value.
    Unset,
    Number(f64),
    Text(String),
}

#[derive(Debug, Clone, Default)]
pub struct Entity {
    pub kind: i64,
    pub form: i64,
    /// The matrix that moves this entity, or zero.
    pub matrix: Id,
    pub values: Vec<Value>,
}

impl Entity {
    /// A number; zero when it is left out within the record, `None` behind its end.
    pub fn number(&self, i: usize) -> Option<f64> {
        match self.values.get(i)? {
            Value::Number(n) => Some(*n),
            Value::Unset => Some(0.0),
            Value::Text(_) => None,
        }
    }

    pub fn numbers<const N: usize>(&self, from: usize) -> Option<[f64; N]> {
        let mut all = [0.0; N];
        for (k, x) in all.iter_mut().enumerate() {
            *x = self.number(from + k)?;
        }
        Some(all)
    }

    pub fn whole(&self, i: usize) -> Option<i64> {
        let n = self.number(i)?;
        (n.fract() == 0.0 && n.abs() < 1e15).then_some(n as i64)
    }

    /// A count of things that take at least `each` values, so it cannot be more than the record has room for.
    pub fn count(&self, i: usize, each: usize) -> Option<usize> {
        let n = usize::try_from(self.whole(i)?).ok()?;
        (n * each.max(1) <= self.values.len()).then_some(n)
    }

    /// The entity a value points to.
    pub fn id(&self, i: usize) -> Option<Id> {
        usize::try_from(self.whole(i)?).ok().filter(|&n| n > 0)
    }

    pub fn ids(&self, from: usize, count: usize) -> impl Iterator<Item = Option<Id>> + '_ {
        (from..from + count).map(|i| self.id(i))
    }
}

/// What the global section says that matters for the shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Global {
    /// Millimetres of one unit of the file.
    pub unit: f64,
    /// Points closer than this are the same, in millimetres.
    pub resolution: f64,
}

#[derive(Debug)]
pub struct File {
    pub global: Global,
    entities: Vec<Entity>,
    places: FxHashMap<Id, usize>,
    order: Vec<Id>,
}

/// Why nothing can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broken {
    /// No entities at all: not an IGES file, or an empty one.
    Empty,
    /// The end of the file is missing.
    CutShort,
    /// The compressed or the binary form, or a STEP file under a wrong name.
    OtherForm,
}

struct Line<'a> {
    text: &'a [u8],
    number: usize,
}

#[derive(Default)]
struct Sections<'a> {
    global: Vec<Line<'a>>,
    directory: Vec<Line<'a>>,
    parameters: Vec<Line<'a>>,
    ended: bool,
}

fn number_in(field: &[u8]) -> i64 {
    std::str::from_utf8(field).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

/// Lines of the text; where there are no line ends, every 80 letters are one.
fn lines(text: &[u8]) -> Vec<&[u8]> {
    let mut all: Vec<&[u8]> = Vec::new();
    for line in text.split(|&b| b == b'\n' || b == b'\r') {
        if line.len() >= 160 {
            all.extend(line.chunks(80));
        } else if !line.is_empty() {
            all.push(line);
        }
    }
    all
}

fn sections(text: &[u8]) -> Result<Sections<'_>, Broken> {
    let mut s = Sections::default();
    if text.trim_ascii_start().starts_with(b"ISO-10303-21") {
        return Err(Broken::OtherForm);
    }
    for line in lines(text) {
        let Some(&letter) = line.get(72) else { continue };
        let number = usize::try_from(number_in(&line[73..line.len().min(80)])).unwrap_or(0);
        let made = |to: usize| Line { text: &line[..to], number };
        match letter {
            b'S' if s.directory.is_empty() => {}
            b'G' => s.global.push(made(72)),
            b'D' => s.directory.push(made(72)),
            b'P' => s.parameters.push(made(72)),
            b'T' if !s.directory.is_empty() => s.ended = true,
            b'C' | b'B' if s.directory.is_empty() && s.global.is_empty() && s.parameters.is_empty() => return Err(Broken::OtherForm),
            _ => {}
        }
    }
    Ok(s)
}

/// Reads values separated by one letter up to another.
struct Scanner<'a> {
    text: &'a [u8],
    at: usize,
    between: u8,
    last: u8,
}

impl Scanner<'_> {
    fn blanks(&mut self) {
        while self.text.get(self.at).is_some_and(|b| *b <= b' ') {
            self.at += 1;
        }
    }

    /// A text is written as its length, an H, and the letters.
    fn text_value(&mut self) -> Option<String> {
        let digits = self.text[self.at..].iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 || self.text.get(self.at + digits) != Some(&b'H') {
            return None;
        }
        let length: usize = std::str::from_utf8(&self.text[self.at..self.at + digits]).ok()?.parse().ok()?;
        let from = self.at + digits + 1;
        let letters = self.text.get(from..from.checked_add(length)?)?;
        self.at = from + length;
        Some(String::from_utf8_lossy(letters).into_owned())
    }

    /// The next value, and whether the record goes on. `None` behind the end of the text.
    fn next(&mut self) -> Option<(Value, bool)> {
        self.blanks();
        let text = self.text_value();
        let from = self.at;
        while self.text.get(self.at).is_some_and(|&b| b != self.between && b != self.last) {
            self.at += 1;
        }
        let end = *self.text.get(self.at)?;
        let value = match text {
            Some(t) => Value::Text(t),
            None => plain_value(&self.text[from..self.at]),
        };
        self.at += 1;
        Some((value, end == self.between))
    }

    fn record(&mut self) -> Option<Vec<Value>> {
        let mut all = Vec::new();
        loop {
            let (value, more) = self.next()?;
            all.push(value);
            if !more {
                return Some(all);
            }
        }
    }
}

fn plain_value(raw: &[u8]) -> Value {
    let word: String = raw.iter().filter(|b| **b > b' ').map(|&b| if b == b'D' || b == b'd' { 'E' } else { b as char }).collect();
    match word.parse::<f64>() {
        _ if word.is_empty() => Value::Unset,
        Ok(n) if n.is_finite() => Value::Number(n),
        _ => Value::Text(word),
    }
}

/// The text of the global section, and the two letters it sets for all that follows.
fn global_record(lines: &[Line]) -> (Vec<Value>, u8, u8) {
    let text: Vec<u8> = lines.iter().flat_map(|l| l.text.iter().copied()).collect();
    let mut s = Scanner { text: &text, at: 0, between: b',', last: b';' };
    // The first two values are the letters themselves; left out they are a comma and a semicolon.
    let letter = |usual: u8, s: &mut Scanner| {
        s.blanks();
        if text[s.at..].starts_with(b"1H") && text.len() > s.at + 2 {
            let found = text[s.at + 2];
            s.at += 3;
            found
        } else {
            usual
        }
    };
    let between = letter(b',', &mut s);
    s.between = between;
    if text.get(s.at) == Some(&between) {
        s.at += 1;
    }
    let last = letter(b';', &mut s);
    s.last = last;
    if text.get(s.at) == Some(&between) {
        s.at += 1;
    }
    // A section that lacks its end still has the values up to there.
    let mut values = Vec::new();
    while let Some((v, more)) = s.next() {
        values.push(v);
        if !more {
            break;
        }
    }
    (values, between, last)
}

/// Millimetres of a unit by its number or its name.
fn unit_length(flag: i64, name: &str) -> f64 {
    match flag {
        1 => 25.4,
        2 => 1.0,
        4 => 304.8,
        5 => 1_609_344.0,
        6 => 1000.0,
        7 => 1_000_000.0,
        8 => 0.0254,
        9 => 0.001,
        10 => 10.0,
        11 => 0.000_025_4,
        3 => match name.trim().to_ascii_uppercase().as_str() {
            "IN" | "INCH" => 25.4,
            "FT" => 304.8,
            "MI" => 1_609_344.0,
            "M" => 1000.0,
            "KM" => 1_000_000.0,
            "MIL" => 0.0254,
            "UM" => 0.001,
            "CM" => 10.0,
            "UIN" => 0.000_025_4,
            _ => 1.0,
        },
        _ => 1.0,
    }
}

impl Global {
    /// The values are counted from the third one of the section.
    fn from_values(values: &[Value]) -> Global {
        let number = |i: usize| if let Some(Value::Number(n)) = values.get(i - 3) { Some(*n) } else { None };
        let name = if let Some(Value::Text(t)) = values.get(15 - 3) { t.as_str() } else { "" };
        let unit = unit_length(number(14).unwrap_or(1.0) as i64, name);
        let resolution = number(19).filter(|r| *r > 0.0).unwrap_or(1e-4) * unit;
        Global { unit, resolution }
    }
}

impl File {
    pub fn parse(text: &[u8]) -> Result<File, Broken> {
        let s = sections(text)?;
        if s.directory.is_empty() {
            return Err(Broken::Empty);
        }
        let (values, between, last) = global_record(&s.global);
        let mut file = File { global: Global::from_values(&values), entities: Vec::new(), places: FxHashMap::default(), order: Vec::new() };
        let lines: FxHashMap<usize, usize> = s.parameters.iter().enumerate().map(|(i, l)| (l.number, i)).collect();
        let mut missing = false;
        let mut i = 0;
        while i + 1 < s.directory.len() {
            let [first, second] = [&s.directory[i], &s.directory[i + 1]];
            // One of a pair of lines may have been lost.
            if first.number.is_multiple_of(2) || second.number != first.number + 1 {
                i += 1;
                continue;
            }
            i += 2;
            let field = |l: &Line, k: usize| number_in(l.text.get(k * 8..k * 8 + 8).unwrap_or_default());
            let start = usize::try_from(field(first, 1)).ok().and_then(|n| lines.get(&n));
            missing |= start.is_none();
            let mut entity = Entity {
                kind: field(first, 0),
                form: field(second, 4),
                matrix: usize::try_from(field(first, 6)).unwrap_or(0),
                values: Vec::new(),
            };
            if let Some(&start) = start {
                match parameters(&s.parameters[start..], first.number, between, last) {
                    Some(values) => entity.values = values,
                    None => missing = true,
                }
            }
            file.places.insert(first.number, file.entities.len());
            file.order.push(first.number);
            file.entities.push(entity);
        }
        if missing && !s.ended {
            return Err(Broken::CutShort);
        }
        Ok(file)
    }

    pub fn get(&self, id: Id) -> Option<&Entity> {
        self.places.get(&id).map(|&i| &self.entities[i])
    }

    /// All entities in the order of the directory.
    pub fn iter(&self) -> impl Iterator<Item = (Id, &Entity)> {
        self.order.iter().copied().zip(&self.entities)
    }
}

/// The values of one entity without the leading number of its kind. The lines that belong to it say so themselves,
/// which is more to be trusted than the count in the directory.
fn parameters(lines: &[Line], id: Id, between: u8, last: u8) -> Option<Vec<Value>> {
    let owner = |l: &Line| number_in(l.text.get(64..72).unwrap_or_default());
    let mut text: Vec<u8> = Vec::new();
    let own = lines.iter().enumerate().take_while(|(i, l)| *i == 0 || owner(l) == id as i64);
    for (_, line) in own {
        let part = &line.text[..line.text.len().min(64)];
        text.extend(part);
        text.resize(text.len() + 64 - part.len(), b' ');
    }
    let mut values = Scanner { text: &text, at: 0, between, last }.record()?;
    values.remove(0);
    Some(values)
}
