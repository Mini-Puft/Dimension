//! Prints Dimension's manual as a PDF, to read or hand out, with the Edge browser of Windows, without a window.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::{Done, manual};

const LICENCE: &str = "Copyright 2026 Mini-Puft (https://github.com/Mini-Puft). You may copy, change and pass on this manual if you name its source: Creative Commons Attribution 4.0 International, https://creativecommons.org/licenses/by/4.0/";
const STYLE: &str = "
@page { size: A4; margin: 18mm 17mm }
body { font: 10.5pt/1.5 'Segoe UI', sans-serif; color: #1d2430 }
h1 { font-size: 25pt; line-height: 1.2; margin: 60mm 0 6mm } h2 { font-size: 18pt; break-before: page; margin: 0 0 5mm; color: #14508c }
h3 { font-size: 12.5pt; margin: 7mm 0 2mm } h2, h3 { break-after: avoid }
table { border-collapse: collapse; width: 100%; margin: 3mm 0; font-size: 9.5pt } th { text-align: left; border-bottom: 1pt solid #1d2430 }
td, th { padding: 1.2mm 3mm 1.2mm 0; vertical-align: top } td { border-bottom: .4pt solid #c9ced6 } tr, figure { break-inside: avoid }
figure { margin: 5mm 0; text-align: center } figure img { max-width: 100%; max-height: 95mm } figcaption { font-size: 9pt; color: #4a5568; margin-top: 2mm }
code { font: 9.3pt Consolas, monospace; background: #f1f3f6; padding: 0 1mm } pre code { display: block; padding: 2mm }
";

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The address of a file for the browser.
fn address(path: &Path) -> String {
    let mut out = String::from("file:///");
    for byte in path.to_string_lossy().replace('\\', "/").bytes() {
        if byte.is_ascii_alphanumeric() || b"/:.-_~".contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

/// What stands before and after a part of the text.
fn element(tag: &Tag) -> Done<(String, &'static str)> {
    let same = |name: &str, end| (format!("<{name}>"), end);
    Ok(match tag {
        Tag::Paragraph => same("p", "</p>\n"),
        Tag::Heading { level, .. } => (format!("<{level}>"), ["</h1>\n", "</h2>\n", "</h3>\n", "</h4>\n", "</h5>\n", "</h6>\n"][*level as usize - 1]),
        Tag::BlockQuote(_) => same("blockquote", "</blockquote>\n"),
        Tag::CodeBlock(CodeBlockKind::Fenced(_) | CodeBlockKind::Indented) => same("pre><code", "</code></pre>\n"),
        Tag::List(None) => same("ul", "</ul>\n"),
        Tag::List(Some(first)) => (format!("<ol start=\"{first}\">"), "</ol>\n"),
        Tag::Item => same("li", "</li>\n"),
        Tag::Table(_) => same("table", "</tbody></table>\n"),
        // A heading of its own is repeated where a table goes on over the page.
        Tag::TableHead => same("thead><tr", "</tr></thead><tbody>\n"),
        Tag::TableRow => same("tr", "</tr>\n"),
        Tag::Emphasis => same("em", "</em>"),
        Tag::Strong => same("strong", "</strong>"),
        Tag::Link { dest_url, .. } => (format!("<a href=\"{}\">", escaped(dest_url)), "</a>"),
        other => return Err(format!("The manual holds something that cannot be printed yet: {other:?}").into()),
    })
}

/// The Markdown as a web page's body. A picture becomes a figure with its caption; `folder` is where the pictures lie.
fn body(markdown: &str, folder: &Path) -> Done<String> {
    let mut out = String::new();
    let mut ends: Vec<&str> = Vec::new();
    // The columns of the table being written, which of them comes next, and whether the row is its first.
    let (mut columns, mut column, mut head) = (Vec::new(), 0, false);
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                out += &format!("<figure><img src=\"{}\"><figcaption>", address(&folder.join(&*dest_url)));
                ends.push("</figcaption></figure>");
            }
            Event::Start(Tag::TableCell) => {
                let place = match columns.get(column) {
                    Some(Alignment::Right) => " style=\"text-align: right\"",
                    Some(Alignment::Center) => " style=\"text-align: center\"",
                    _ => "",
                };
                column += 1;
                out += &format!("<{}{place}>", if head { "th" } else { "td" });
                ends.push(if head { "</th>" } else { "</td>" });
            }
            Event::Start(tag) => {
                match &tag {
                    Tag::Table(given) => columns = given.clone(),
                    Tag::TableHead | Tag::TableRow => (column, head) = (0, tag == Tag::TableHead),
                    _ => {}
                }
                let (start, end) = element(&tag)?;
                out += &start;
                ends.push(end);
            }
            Event::End(tag) => {
                out += ends.pop().ok_or("The manual ends something it did not begin.")?;
                if tag == TagEnd::TableHead {
                    head = false;
                }
            }
            Event::Text(text) => out += &escaped(&text),
            Event::Code(text) => out += &format!("<code>{}</code>", escaped(&text)),
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out += "<br>\n",
            Event::Rule => out += "<hr>\n",
            other => return Err(format!("The manual holds something that cannot be printed yet: {other:?}").into()),
        }
    }
    // A figure stands by itself, not in a paragraph.
    Ok(out.replace("<p><figure>", "<figure>").replace("</figure></p>", "</figure>"))
}

fn edge() -> Done<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|folder| PathBuf::from(folder).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|path| path.is_file())
        .ok_or_else(|| "The Edge browser, which prints the manual, was not found.".into())
}

/// Whether the file is there to its end.
fn whole(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|raw| raw.trim_ascii_end().ends_with(b"%%EOF"))
}

pub fn print(root: &Path, out: &Path) -> Done {
    let out = std::path::absolute(out)?;
    if out.exists() {
        std::fs::remove_file(&out)?;
    }
    let folder = manual::folder(root);
    let text = std::fs::read_to_string(folder.join("document.md"))?.replace("\r\n", "\n");
    let (_, text) = text.split_once("\n---\n").ok_or("The manual has no head.")?;
    let page = format!(
        "<!doctype html><html lang=en><meta charset=utf-8><title>Dimension manual</title><style>{STYLE}</style><body>{}<p><small>{LICENCE}</small></p>",
        body(text, &folder)?
    );
    let own = std::env::temp_dir().join(format!("dimension-manual-{}", std::process::id()));
    std::fs::create_dir_all(&own)?;
    let html = own.join("manual.html");
    std::fs::write(&html, page)?;
    let (mut profile, mut target) = (std::ffi::OsString::from("--user-data-dir="), std::ffi::OsString::from("--print-to-pdf="));
    profile.push(own.join("edge"));
    target.push(&out);
    Command::new(edge()?).args(["--headless", "--disable-gpu", "--no-pdf-header-footer"]).arg(profile).arg(target).arg(address(&html)).output()?;
    // Edge hands the work to a process of its own and is back at once.
    let began = Instant::now();
    while !whole(&out) && began.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(250));
    }
    // Edge holds its files for a moment longer.
    let printed = Instant::now();
    while std::fs::remove_dir_all(&own).is_err() && own.exists() && printed.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(250));
    }
    if !whole(&out) {
        return Err("Edge printed nothing.".into());
    }
    println!("{} {}", out.display(), std::fs::metadata(&out)?.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_a_page() {
        let made = body("## 1 A & B\n\n- **x** `<y>`\n\n![Figure 1-1. A pin](figures/a.png)\n\n| a | b |\n| --- | --: |\n| 1 | 2 |\n", Path::new(r"C:\My Parts")).unwrap();
        assert_eq!(
            made.replace('\n', ""),
            "<h2>1 A &amp; B</h2><ul><li><strong>x</strong> <code>&lt;y&gt;</code></li></ul>\
             <figure><img src=\"file:///C:/My%20Parts/figures/a.png\"><figcaption>Figure 1-1. A pin</figcaption></figure>\
             <table><thead><tr><th>a</th><th style=\"text-align: right\">b</th></tr></thead><tbody><tr><td>1</td><td style=\"text-align: right\">2</td></tr></tbody></table>"
        );
    }

    #[test]
    fn the_whole_manual_can_be_printed() {
        let folder = manual::folder(crate::root());
        let text = std::fs::read_to_string(folder.join("document.md")).unwrap();
        assert!(body(&text, &folder).unwrap().contains("<figure>"));
    }
}
