//! The rule book, the figures of the standards, and the rules the checker tests.

use std::path::Path;

use dimension_document::{DraftError, Map, paths};
use dimension_library::rulebook::Source;
use dimension_review::RULES;
use dimension_sheet::value::quoted;
use serde_json::json;

use super::fields;
use crate::schema::{flag, text as word, whole};
use crate::tool::{Answer, Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "find_rule",
            "Look",
            "Look up the rule book: drafting rules in plain words, each linked to the tools that draw it, the check that enforces it, and the section, page and figure it comes from in the standards. Start here before the standards themselves.",
            "find_rule(query='radius leader')",
            |s, a| {
                let book = s.rules()?;
                if !["query", "topic", "tool", "check"].iter().any(|k| a.yes(k)) {
                    return Ok(map! {"topics": book.topics(), "rules": book.entries().len(), "next": "find_rule(topic='dimensions') or find_rule(query='...')"}.into());
                }
                let found = book.find(a.must("query"), a.word("topic"), a.word("tool"), a.word("check"), a.whole("limit").unwrap_or(8))?;
                // A textbook nobody has here is no help; a standard is worth naming all the same.
                let known = |x: &&Source| s.standards.has(&x.document) || ["ansi", "asme", "aws", "iso"].contains(&x.document.split('-').next().unwrap_or_default());
                // A source that is not in the library is still where the rule is stated, for whoever has a copy.
                let source = |x: &Source| {
                    let there = if s.standards.has(&x.document) { "" } else { ", not in this library" };
                    format!("{} {} (page {}{there})", x.document, x.section.as_deref().unwrap_or(""), x.page).replace("  ", " ")
                };
                let rows: Vec<_> = (found.into_iter())
                    .map(|rule| {
                        json!({
                            "id": rule.id, "title": rule.title, "rule": rule.rule, "tools": rule.tools, "checks": rule.checks,
                            "sources": rule.sources.iter().filter(|x| known(x)).map(source).collect::<Vec<_>>(),
                            "example": book.example(&rule.id).is_some(),
                        })
                    })
                    .collect();
                Ok(map! {"rules": rows, "next": "get_rule(id=...) for the links to pages and figures."}.into())
            },
        )
        .takes([
            ("query", word("Words to look for, for example 'radius leader' or 'section ribs'. Leave out to list a whole topic.")),
            ("topic", word("One of: views, sections, lines, dimensions, holes, tolerances, gdt, symbols, sheet, assemblies.")),
            ("tool", word("Only rules that this tool draws, for example 'add_hole_callout'.")),
            ("check", word("The rule behind a check_drawing finding, by its code, for example 'LEADER_FLAT'.")),
            ("limit", whole("How many to return. Default 8.")),
        ])
        .only_looks(),
        Tool::new(
            "get_rule",
            "Look",
            "One rule from the rule book with all its links: the source passages (document, section, page, figure), the tools that draw it and the checks that enforce it.",
            "get_rule(id='radius')",
            |s, a| {
                let book = s.rules()?;
                let rule = book.get(a.must("id"))?;
                let mut out = fields(rule);
                for source in out.get_mut("sources").and_then(serde_json::Value::as_array_mut).into_iter().flatten().filter_map(|x| x.as_object_mut()) {
                    let has = source.get("document").and_then(|d| d.as_str()).is_some_and(|d| s.standards.has(d));
                    source.insert("in_library".into(), has.into());
                }
                if let Some(example) = book.example(&rule.id) {
                    let mut shown = fields(example);
                    shown.insert("see".into(), format!("show_rule_example(id='{}')", rule.id).into());
                    out.insert("example".into(), shown.into());
                }
                out.insert("next".into(), "read_standard(document=..., page=...) for the exact wording; show_standard_page(document=..., page=...) for the figure. A source with in_library: false is a standard the person does not have here: name it, but do not claim to have read it. A source with checked: false was found by search and has not been compared with the page by a person.".into());
                Ok(out.into())
            },
        )
        .takes([("id", word("Rule id from find_rule, for example 'radius'."))])
        .needs(&["id"])
        .only_looks(),
        Tool::new(
            "show_rule_example",
            "Look",
            "Show the worked example of a rule: a small drawing made with Dimension that shows the rule done properly, with the tool calls that drew it. Pass svg=True to get the same figure as vector text.",
            "show_rule_example(id='holes')",
            |s, a| {
                let (book, id) = (s.rules()?, a.must("id"));
                let read = |path: &Path| std::fs::read(path).map_err(|e| DraftError(paths::failure(&e, path)));
                let picture = read(&book.example_file(id, "png")?)?;
                let mut values = map! {"rule": id};
                values.extend(book.example(id).map(fields).unwrap_or_default());
                if a.yes("svg") {
                    let drawn = book.example_file(id, "svg")?;
                    values.insert("svg".into(), paths::read_text(&drawn).map_err(|e| DraftError(paths::failure(&e, &drawn)))?.into());
                }
                Ok(Answer { values, picture: Some(picture) })
            },
        )
        .takes([
            ("id", word("Rule id from find_rule, for example 'radius'.")),
            ("svg", flag("Return the figure as SVG text as well as the picture. Default false.")),
        ])
        .needs(&["id"])
        .only_looks(),
        Tool::new(
            "list_figures",
            "Look",
            "List the figures of a document in the standards library by number, title and page, or find one by its number or words in its title.",
            "list_figures(document='asme-y14-5', query='counterbore')",
            |s, a| {
                let found = s.standards.figures(a.must("document"), a.word("query"))?;
                Ok(map! {
                    "document": a.must("document"), "figures": found[..found.len().min(200)], "total": found.len(),
                    "next": "show_standard_page(document=..., page=...) shows the page a figure is on.",
                }
                .into())
            },
        )
        .takes([
            ("document", word("Document id from list_standards, for example 'asme-y14-5'.")),
            ("query", word("A figure number such as '7-12', or words from its title. Leave out for all.")),
        ])
        .needs(&["document"])
        .only_looks(),
        Tool::new(
            "show_figure",
            "Look",
            "Show one figure of a document in the standards library, cut out with its caption (the whole page when the figure could not be cut out cleanly).",
            "show_figure(document='asme-y14-5', figure='4-35')",
            |s, a| {
                let (document, figure) = (a.must("document"), a.must("figure"));
                let found = s.standards.figures(document, Some(figure))?;
                let Some(row) = found.first() else {
                    refuse!("{document} has no figure {}. list_figures(document='{document}') lists them.", quoted(figure));
                };
                let picture = s.standards.figure_image(document, &row.number)?;
                let values = map! {"document": document, "figure": row.number, "title": row.title, "page": row.page, "cut_out": row.crop.as_ref().is_some_and(|c| !c.is_empty())};
                Ok(Answer { values, picture: Some(picture) })
            },
        )
        .takes([
            ("document", word("Document id from list_standards, for example 'asme-y14-5'.")),
            ("figure", word("The figure number as list_figures gives it, for example '4-35'.")),
        ])
        .needs(&["document", "figure"])
        .only_looks(),
        Tool::new(
            "list_rules",
            "Look",
            "List the drafting rules that check_drawing tests.",
            "list_rules()",
            |_, _| Ok(map! {"rules": RULES.iter().map(|(code, says)| ((*code).into(), (*says).into())).collect::<Map>()}.into()),
        )
        .only_looks(),
    ]
}
