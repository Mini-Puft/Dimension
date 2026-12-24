//! Review: showing the drawing to the person, and dealing with the marks they make on it.

use dimension_document::marks::{Status, Who, summary};
use dimension_document::{MarkEdit, Result, paths};
use serde_json::json;

use super::{counted, save};
use crate::args::Args;
use crate::presence::Opened;
use crate::schema::{flag, mark, one_of, text as word};
use crate::session::Session;
use crate::tool::{Answer, Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "open_for_review",
            "Review",
            "Save the finished drawing and open it in the Dimension window, so the person can mark it up: drag a red box or circle over things, or click them, and write what should change. Tell them what the result says, then wait for 'see my notes'.",
            "open_for_review()",
            open_for_review,
        )
        .takes([
            ("message", word("A line for the person, shown in the answer you relay (for example what to look at first).")),
            ("path", word("Where to save the drawing (.dsd) when it has not been saved before.")),
        ]),
        Tool::new(
            "list_markups",
            "Review",
            "Read the person's review marks from the drawing file as saved in the window: each note, what was said since, its shape and rule, the items it is on as they are now, and where it is. Ask about an unclear note with ask_markup; never guess.",
            "list_markups(status='open')",
            |s, a| {
                let mut reread = false;
                if s.doc.disk_changed() {
                    if s.doc.dirty {
                        refuse!(
                            "{} was saved in the window since this session read it, and this session has changes of its own that are not saved. \
                             Call save_drawing first (your changes are kept, and the person's new notes are taken into the file), or open_drawing to read the file again and drop your changes. Then call list_markups.",
                            drawing_name(s)
                        );
                    }
                    s.doc.reload()?;
                    reread = true;
                }
                let all = s.doc.marks()?;
                let wanted = a.filled("status").unwrap_or("all");
                let mut rows = vec![];
                for mark in all.iter().filter(|m| wanted == "all" || m.status.key() == wanted) {
                    rows.push(s.doc.describe_mark(mark)?);
                }
                let mut out = map! {"drawing_file": s.doc.path.as_deref().map(paths::shown), "read_again_from_disk": reread};
                out.extend(counted(s)?);
                out.insert("marks".into(), json!(rows));
                let next = if all.is_empty() {
                    "There are no review marks in this drawing. If the person says they made some, they have not saved yet (Ctrl+S in the window): ask them to save, then call list_markups again."
                } else {
                    "Look where each mark is with render_preview(markups=true). Make each correction, run check_drawing, then reply_markup(number, what was done) on each and save_drawing. \
                     A mark whose note is unclear, or that cannot be done as asked, must be asked about with ask_markup and in chat: do not guess."
                };
                out.insert("next".into(), next.into());
                Ok(out.into())
            },
        )
        .takes([("status", one_of(&["open", "question", "done", "all"], "Only marks with this status. Default all."))])
        .only_looks(),
        Tool::new(
            "reply_markup",
            "Review",
            "Answer a review mark after acting on it: say what was changed. Marks it done (green in the window) unless done=false. Save afterwards so the person sees it.",
            "reply_markup(number=1, text='Moved the 45 dimension below the view.')",
            |s, a| {
                let status = if a.maybe("done").unwrap_or(true) { "done" } else { "open" };
                let mark = s.doc.edit_mark(a.value("number").clone(), &MarkEdit { note: None, status: Some(status), say: Some((Who::Ai, a.must("text"))) })?;
                let left: Vec<_> = s.doc.marks()?.iter().filter(|m| m.status == Status::Open).map(|m| m.number).collect();
                let next = if left.is_empty() {
                    "save_drawing when the marks are answered: the window then shows them.".into()
                } else {
                    format!("Marks still open: {}.", left.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))
                };
                Ok(map! {"number": mark.number, "status": mark.status.key(), "still_open": left, "next": next}.into())
            },
        )
        .takes([
            ("number", mark()),
            ("text", word("What was done, in a sentence, for example 'Moved the 45 dimension below the view and added the R3 callout.'")),
            ("done", flag("False to leave the mark open, when only part of it is done yet. Default true.")),
        ])
        .needs(&["number", "text"]),
        Tool::new(
            "ask_markup",
            "Review",
            "Ask the person about a review mark whose note is unclear or cannot be done as asked. The mark turns amber in the window with the question; put the same question to the person in chat. Save afterwards.",
            "ask_markup(number=2, question='Which of the two 12 dimensions do you mean, the upper or the lower?')",
            |s, a| {
                let mark = s.doc.edit_mark(a.value("number").clone(), &MarkEdit { note: None, status: Some("question"), say: Some((Who::Ai, a.must("question"))) })?;
                let next = "save_drawing so the window shows the question, and ask the person the same in chat. Their answer comes in chat, or in the window: list_markups then shows the mark open again with the answer in its thread.";
                Ok(map! {"number": mark.number, "status": mark.status.key(), "next": next}.into())
            },
        )
        .takes([
            ("number", mark()),
            ("question", word("The question, with the choices where there are some, for example 'Tolerance on the 25 bore: H7, or the general tolerance?'")),
        ])
        .needs(&["number", "question"]),
        Tool::new(
            "delete_markup",
            "Review",
            "Delete one review mark and its notes. For a mark made by mistake; a mark that was dealt with is answered with reply_markup and kept until the person clears it.",
            "delete_markup(number=3)",
            |s, a| {
                let mut out = map! {"removed": s.doc.delete_mark(a.value("number").clone())?};
                out.extend(counted(s)?);
                Ok(out.into())
            },
        )
        .takes([("number", mark())])
        .needs(&["number"]),
        Tool::new(
            "clear_markups",
            "Review",
            "Remove the review marks that are done (or those of another status, or all) from the drawing, once the person has seen the answers.",
            "clear_markups()",
            |s, a| {
                let mut out = map! {"removed": s.doc.clear_marks(a.filled("status").unwrap_or("done"))?};
                out.extend(counted(s)?);
                Ok(out.into())
            },
        )
        .takes([("status", one_of(&["done", "open", "question", "all"], "Which marks to remove. Default done."))]),
    ]
}

fn drawing_name(s: &Session) -> String {
    s.doc.path.as_deref().map(paths::name).unwrap_or_default()
}

fn open_for_review(s: &mut Session, a: &Args) -> Result<Answer> {
    if !s.anything_drawn() {
        refuse!("There is nothing to review yet: the drawing has no views. Make the drawing first.");
    }
    let target = a.filled("path").map(|p| s.writable(p, &["dsd"])).transpose()?;
    if target.is_none() && s.doc.path.is_none() {
        refuse!("This drawing has never been saved, so there is no file to open in the window. Give path='<folder>/<name>.dsd' (or call save_drawing first); the review notes are kept in that file.");
    }
    let on_disk = s.doc.path.as_ref().is_some_and(|p| p.is_file());
    let saved = if target.is_some() || s.doc.dirty || s.doc.disk_changed() || !on_disk {
        save(s, target.as_deref())?
    } else {
        map! {"saved": s.doc.path.as_deref().map(paths::shown)}
    };
    let file = s.doc.path.clone().unwrap_or_default();
    let window = match (s.show_window)(&file)? {
        Opened::Already => "already open: it was brought to the front and shows the saved drawing",
        Opened::Started => "started",
    };
    let mut tell = format!(
        "The drawing {} is open in the Dimension window for you to review. Press 'Mark box' or 'Mark circle' on the toolbar, then drag a box or a circle over anything that should change \
         (or click a dimension or note; Shift-click adds more) and type what you want in the note that opens. A box dragged left to right takes what lies entirely inside it, \
         dragged right to left everything it touches; the handles on a mark resize it. Save with Ctrl+S when you are done and tell me: see my notes.",
        drawing_name(s)
    );
    if let Some(message) = a.filled("message") {
        tell = format!("{} {tell}", message.trim());
    }
    let mut out = map! {
        "saved": saved["saved"],
        "window": window,
        "tell_the_person": tell,
        "next": "Relay tell_the_person, then stop and wait. When the person says they have marked it, call list_markups.",
    };
    if let Some(note) = saved.get("note") {
        out.insert("note".into(), note.clone());
    }
    let waiting = summary(&s.doc.marks()?);
    if !waiting.is_empty() {
        out.insert("review_notes".into(), waiting.into());
    }
    Ok(out.into())
}
