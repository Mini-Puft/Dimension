//! Says what is wrong with a JSON text in the words of Python, which the messages of the program quote.
//!
//! `serde_json` reads the file. Only when it refuses one is the text gone through here, for the place and the wording.

/// The line of the first fault and what it is; None when Python would have read the text.
pub fn complaint(text: &str) -> Option<(usize, String)> {
    let mut walk = Walk { chars: text.chars().collect(), at: 0 };
    let (at, message) = walk.document().err()?;
    let line = 1 + walk.chars[..at.min(walk.chars.len())].iter().filter(|c| **c == '\n').count();
    Some((line, message.to_owned()))
}

type Step = Result<(), (usize, &'static str)>;

struct Walk {
    chars: Vec<char>,
    at: usize,
}

impl Walk {
    fn next(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn blanks(&mut self) {
        while matches!(self.next(), Some(' ' | '\t' | '\n' | '\r')) {
            self.at += 1;
        }
    }

    fn document(&mut self) -> Step {
        self.blanks();
        self.value()?;
        self.blanks();
        if self.at < self.chars.len() { Err((self.at, "Extra data")) } else { Ok(()) }
    }

    fn value(&mut self) -> Step {
        match self.next() {
            Some('"') => self.string(),
            Some('{') => self.list('}'),
            Some('[') => self.list(']'),
            _ => {
                let word = ["null", "true", "false", "NaN", "Infinity", "-Infinity"].into_iter().find(|w| w.chars().eq(self.chars[self.at..].iter().copied().take(w.len())));
                match word {
                    Some(word) => self.at += word.len(),
                    None => return self.number(),
                }
                Ok(())
            }
        }
    }

    fn digits(&mut self) {
        while self.next().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Step {
        let start = self.at;
        if self.next() == Some('-') {
            self.at += 1;
        }
        match self.next() {
            Some('0') => self.at += 1,
            Some('1'..='9') => self.digits(),
            _ => return Err((start, "Expecting value")),
        }
        // A fraction or an exponent without digits is not part of the number.
        for (marks, signs) in [(".", ""), ("eE", "+-")] {
            let before = self.at;
            if self.next().is_some_and(|c| marks.contains(c)) {
                self.at += 1;
                if self.next().is_some_and(|c| signs.contains(c)) {
                    self.at += 1;
                }
                if self.next().is_some_and(|c| c.is_ascii_digit()) { self.digits() } else { self.at = before }
            }
        }
        Ok(())
    }

    /// An object or an array: the two differ in the names before the values.
    fn list(&mut self, end: char) -> Step {
        self.at += 1;
        self.blanks();
        if self.next() == Some(end) {
            self.at += 1;
            return Ok(());
        }
        loop {
            if end == '}' {
                if self.next() != Some('"') {
                    return Err((self.at, "Expecting property name enclosed in double quotes"));
                }
                self.string()?;
                self.blanks();
                if self.next() != Some(':') {
                    return Err((self.at, "Expecting ':' delimiter"));
                }
                self.at += 1;
                self.blanks();
            }
            self.value()?;
            self.blanks();
            let comma = self.at;
            match self.next() {
                Some(c) if c == end => {
                    self.at += 1;
                    return Ok(());
                }
                Some(',') => self.at += 1,
                _ => return Err((comma, "Expecting ',' delimiter")),
            }
            self.blanks();
            if self.next() == Some(end) {
                return Err((comma, if end == '}' { "Illegal trailing comma before end of object" } else { "Illegal trailing comma before end of array" }));
            }
        }
    }

    fn string(&mut self) -> Step {
        let start = self.at;
        loop {
            self.at += 1;
            match self.next() {
                None => return Err((start, "Unterminated string starting at")),
                Some('"') => {
                    self.at += 1;
                    return Ok(());
                }
                Some('\\') => {
                    self.at += 1;
                    match self.next() {
                        None => return Err((start, "Unterminated string starting at")),
                        Some('"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't') => {}
                        Some('u') => {
                            let code = self.chars.get(self.at + 1..self.at + 5);
                            if !code.is_some_and(|c| c.iter().all(char::is_ascii_hexdigit)) {
                                return Err((self.at, "Invalid \\uXXXX escape"));
                            }
                            self.at += 4;
                        }
                        Some(_) => return Err((self.at, "Invalid \\escape")),
                    }
                }
                Some(c) if c < ' ' => return Err((self.at, "Invalid control character at")),
                Some(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faults_are_named_as_python_names_them() {
        let cases = [
            ("{not json", 1, "Expecting property name enclosed in double quotes"),
            ("", 1, "Expecting value"),
            ("{\n\"a\": 1,\n}", 2, "Illegal trailing comma before end of object"),
            ("[1,\n 2,]", 2, "Illegal trailing comma before end of array"),
            ("{\"a\" 1}", 1, "Expecting ':' delimiter"),
            ("[1\n2]", 2, "Expecting ',' delimiter"),
            ("{\"a\": 01}", 1, "Expecting ',' delimiter"),
            ("[\"a\nb\"]", 1, "Invalid control character at"),
            ("\n\"a", 2, "Unterminated string starting at"),
            (r#"["\q"]"#, 1, r"Invalid \escape"),
            (r#"["\u12g4"]"#, 1, r"Invalid \uXXXX escape"),
            (r#"["\u00e"#, 1, r"Invalid \uXXXX escape"),
            (r#"["\u00e9"#, 1, "Unterminated string starting at"),
            ("{}\n\nx", 3, "Extra data"),
        ];
        for (text, line, message) in cases {
            assert_eq!(complaint(text), Some((line, message.to_owned())), "{text}");
        }
        for fine in ["{}", " [1.5e3, -0, null, NaN, -Infinity] ", r#"{"a": "\ud800 ✓"}"#] {
            assert_eq!(complaint(fine), None);
        }
    }
}
