//! Reads the exchange structure of ISO 10303-21: the records of the data section, each with its keyword and values.
//!
//! The reader is forgiving. What it cannot make sense of it skips up to the next semicolon, because a file with one
//! odd record is still worth opening.

use rustc_hash::FxHashMap;

pub type Id = u64;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `$`
    Unset,
    /// `*`
    Derived,
    Number(f64),
    Text(String),
    /// `.NAME.`
    Word(String),
    Ref(Id),
    List(Vec<Value>),
    /// `KEYWORD(value)`
    Typed(String, Vec<Value>),
}

impl Value {
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Typed(_, v) => v.first()?.number(),
            _ => None,
        }
    }

    pub fn reference(&self) -> Option<Id> {
        if let Value::Ref(id) = self { Some(*id) } else { None }
    }

    pub fn list(&self) -> Option<&[Value]> {
        if let Value::List(v) = self { Some(v) } else { None }
    }

    pub fn word(&self) -> Option<&str> {
        if let Value::Word(w) = self { Some(w) } else { None }
    }

    pub fn is_true(&self) -> bool {
        self.word() == Some("T")
    }

    /// The references in a list.
    pub fn references(&self) -> impl Iterator<Item = Id> {
        self.list().unwrap_or_default().iter().filter_map(Value::reference)
    }
}

/// One entity. A complex instance has several parts, a simple one exactly one.
#[derive(Debug, Clone)]
pub struct Record {
    pub parts: Vec<(String, Vec<Value>)>,
}

impl Record {
    pub fn part(&self, keyword: &str) -> Option<&[Value]> {
        self.parts.iter().find(|p| p.0 == keyword).map(|p| p.1.as_slice())
    }

    /// The keyword of a simple instance; the first one of a complex instance.
    pub fn keyword(&self) -> &str {
        &self.parts[0].0
    }

    pub fn is(&self, keyword: &str) -> bool {
        self.parts.iter().any(|p| p.0 == keyword)
    }
}

/// All records of a file.
#[derive(Debug, Default)]
pub struct Exchange {
    records: Vec<(Id, Record)>,
    places: FxHashMap<Id, usize>,
}

impl Exchange {
    /// `None` when the text is not an exchange file, or when its end is missing: half a model must not pass for one.
    pub fn parse(text: &[u8]) -> Option<Exchange> {
        let head = &text[..text.len().min(4096)];
        if !head.windows(12).any(|w| w.eq_ignore_ascii_case(b"ISO-10303-21")) {
            return None;
        }
        let mut made = Exchange::default();
        let mut s = Scanner { text, at: 0 };
        let mut whole = false;
        while let Some(b) = s.peek() {
            if b != b'#' {
                // Header entities, section marks and anything unknown.
                whole |= text[s.at..].get(..16).is_some_and(|w| w.eq_ignore_ascii_case(b"END-ISO-10303-21"));
                s.skip_statement();
                continue;
            }
            match s.record() {
                Some((id, record)) => {
                    made.places.insert(id, made.records.len());
                    made.records.push((id, record));
                }
                None => s.skip_statement(),
            }
        }
        whole.then_some(made)
    }

    pub fn get(&self, id: Id) -> Option<&Record> {
        self.places.get(&id).map(|&i| &self.records[i].1)
    }

    /// The records in the order of the file.
    pub fn iter(&self) -> impl Iterator<Item = (Id, &Record)> {
        self.records.iter().map(|(id, r)| (*id, r))
    }

    pub fn all<'a>(&'a self, keyword: &'a str) -> impl Iterator<Item = (Id, &'a Record)> {
        self.iter().filter(move |(_, r)| r.is(keyword))
    }
}

struct Scanner<'a> {
    text: &'a [u8],
    at: usize,
}

impl Scanner<'_> {
    /// The next byte that is neither space nor comment.
    fn peek(&mut self) -> Option<u8> {
        loop {
            let b = *self.text.get(self.at)?;
            if b <= b' ' {
                self.at += 1;
            } else if b == b'/' && self.text.get(self.at + 1) == Some(&b'*') {
                let rest = &self.text[self.at + 2..];
                self.at += 2 + rest.windows(2).position(|w| w == b"*/").map_or(rest.len(), |p| p + 2);
            } else {
                return Some(b);
            }
        }
    }

    fn take(&mut self, wanted: u8) -> Option<()> {
        (self.peek()? == wanted).then(|| self.at += 1)
    }

    /// Goes behind the next semicolon that is not part of a text or a comment.
    fn skip_statement(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b'\'' => {
                    self.text_value();
                }
                b';' => {
                    self.at += 1;
                    return;
                }
                _ => self.at += 1,
            }
        }
    }

    fn while_byte(&mut self, wanted: impl Fn(u8) -> bool) -> &[u8] {
        let from = self.at;
        while self.text.get(self.at).is_some_and(|&b| wanted(b)) {
            self.at += 1;
        }
        &self.text[from..self.at]
    }

    fn id(&mut self) -> Option<Id> {
        self.take(b'#')?;
        self.peek()?;
        std::str::from_utf8(self.while_byte(|b| b.is_ascii_digit())).ok()?.parse().ok()
    }

    fn keyword(&mut self) -> Option<String> {
        self.peek()?;
        let word = self.while_byte(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'!');
        (!word.is_empty()).then(|| String::from_utf8_lossy(word).to_ascii_uppercase())
    }

    fn record(&mut self) -> Option<(Id, Record)> {
        let id = self.id()?;
        self.take(b'=')?;
        let mut parts = Vec::with_capacity(1);
        if self.peek()? == b'(' {
            self.at += 1;
            while self.peek()? != b')' {
                parts.push((self.keyword()?, self.values()?));
            }
            self.at += 1;
        } else {
            parts.push((self.keyword()?, self.values()?));
        }
        // A missing semicolon is no reason to lose the record.
        if self.peek() == Some(b';') {
            self.at += 1;
        }
        (!parts.is_empty()).then_some((id, Record { parts }))
    }

    /// A list in brackets.
    fn values(&mut self) -> Option<Vec<Value>> {
        self.take(b'(')?;
        let mut all = Vec::new();
        loop {
            match self.peek()? {
                b')' => {
                    self.at += 1;
                    return Some(all);
                }
                b',' => self.at += 1,
                _ => all.push(self.value()?),
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        Some(match self.peek()? {
            b'$' => {
                self.at += 1;
                Value::Unset
            }
            b'*' => {
                self.at += 1;
                Value::Derived
            }
            b'#' => Value::Ref(self.id()?),
            b'(' => Value::List(self.values()?),
            b'\'' => Value::Text(self.text_value()),
            b'"' => {
                self.at += 1;
                self.while_byte(|b| b != b'"');
                self.at += 1;
                Value::Unset
            }
            b'.' if !self.text.get(self.at + 1).is_some_and(u8::is_ascii_digit) => {
                self.at += 1;
                let word = String::from_utf8_lossy(self.while_byte(|b| b != b'.' && b != b',' && b != b')')).trim().to_ascii_uppercase();
                self.take(b'.')?;
                Value::Word(word)
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => {
                let digits = self.while_byte(|b| matches!(b, b'+' | b'-' | b'.' | b'0'..=b'9' | b'e' | b'E' | b'd' | b'D'));
                let digits = std::str::from_utf8(digits).ok()?;
                Value::Number(digits.parse().or_else(|_| digits.replace(['d', 'D'], "E").parse()).ok()?)
            }
            _ => {
                let keyword = self.keyword()?;
                Value::Typed(keyword, self.values()?)
            }
        })
    }

    /// A text in quotes; two quotes in a row stand for one. Coded letters are left as they are.
    fn text_value(&mut self) -> String {
        self.at += 1;
        let mut all = Vec::new();
        while let Some(&b) = self.text.get(self.at) {
            self.at += 1;
            if b == b'\'' {
                if self.text.get(self.at) != Some(&b'\'') {
                    break;
                }
                self.at += 1;
            }
            if b != b'\n' && b != b'\r' {
                all.push(b);
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_but_legal_writing() {
        let text = b"ISO-10303-21;HEADER;FILE_NAME('a;b');ENDSEC;DATA;\n#1 = Cartesian_Point ( 'it''s; #9', ( 1. , -.5E+01,\n/* note; */ 2.5e-3 ) ) ;\n#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));#3=BROKEN(,;#4=X($,LENGTH_MEASURE(25.4),(#1,#2),.T.);ENDSEC;END-ISO-10303-21;";
        let e = Exchange::parse(text).unwrap();
        let p = e.get(1).unwrap().part("CARTESIAN_POINT").unwrap();
        assert_eq!(p[0], Value::Text("it's; #9".into()));
        assert_eq!(p[1], Value::List(vec![Value::Number(1.0), Value::Number(-5.0), Value::Number(0.0025)]));
        assert_eq!(e.get(2).unwrap().part("SI_UNIT").unwrap()[0].word(), Some("MILLI"));
        assert!(e.get(3).is_none());
        let x = &e.get(4).unwrap().parts[0].1;
        assert_eq!(x[1].number(), Some(25.4));
        assert_eq!(x[2].references().collect::<Vec<_>>(), [1, 2]);
        assert!(x[3].is_true());
        assert!(Exchange::parse(b"solid ascii stl").is_none());
        assert!(Exchange::parse(&text[..text.len() - 20]).is_none(), "a file cut short");
    }
}
