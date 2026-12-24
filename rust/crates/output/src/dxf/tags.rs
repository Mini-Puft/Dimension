//! DXF is a list of tags: a group code on one line, its value on the next.

use std::fmt::{Display, Write};

use crate::numbers::repr;
use crate::scene::Pt;

/// Hands out the numbers that identify the parts of a DXF file.
pub struct Handles(u32);

impl Handles {
    pub fn new(first: u32) -> Self {
        Self(first)
    }

    pub fn next(&mut self) -> String {
        let handle = format!("{:X}", self.0);
        self.0 += 1;
        handle
    }

    /// Passes over one number. A block reference takes two: ezdxf keeps the second for a list of attributes, and
    /// staying in step lets the files of both versions be compared line by line.
    pub fn skip(&mut self) {
        self.0 += 1;
    }
}

#[derive(Default)]
pub struct Tags {
    pub text: String,
}

impl Tags {
    fn tag(&mut self, code: i32, value: impl Display) -> &mut Self {
        let _ = writeln!(self.text, "{code:>3}\n{value}");
        self
    }

    pub fn text(&mut self, code: i32, value: &str) -> &mut Self {
        self.tag(code, value)
    }

    pub fn some_text(&mut self, code: i32, value: Option<&str>) -> &mut Self {
        match value {
            Some(value) => self.tag(code, value),
            None => self,
        }
    }

    pub fn int(&mut self, code: i32, value: i32) -> &mut Self {
        self.tag(code, value)
    }

    pub fn real(&mut self, code: i32, value: f64) -> &mut Self {
        self.tag(code, repr(value))
    }

    /// A point with a height of zero: x, y and z have the codes n, n + 10 and n + 20.
    pub fn point(&mut self, code: i32, p: Pt) -> &mut Self {
        self.point2(code, p).real(code + 20, 0.0)
    }

    pub fn point2(&mut self, code: i32, p: Pt) -> &mut Self {
        self.real(code, p[0]).real(code + 10, p[1])
    }

    pub fn entity(&mut self, kind: &str, handle: &str, owner: &str, layer: &str) -> &mut Self {
        self.text(0, kind).text(5, handle).text(330, owner).text(100, "AcDbEntity").text(8, layer)
    }

    pub fn table_entry(&mut self, kind: &str, handle: &str, table: &str, class: &str, name: &str) -> &mut Self {
        let code = if kind == "DIMSTYLE" { 105 } else { 5 };
        self.text(0, kind).text(code, handle).text(330, table).text(100, "AcDbSymbolTableRecord").text(100, class).text(2, name)
    }
}
