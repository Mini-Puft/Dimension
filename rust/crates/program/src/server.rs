//! The MCP server on standard input and output.
//!
//! The stdio transport is one JSON-RPC message per line, UTF-8, no embedded newlines. Nothing else may be written to
//! standard output; whatever there is to say besides goes to standard error.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dimension_document::{Kit, Map};
use dimension_geom::progress;
use dimension_sheet::value::truthy;
use dimension_tools::NONE_ADDED;
use dimension_tools::{Session, TOOLS, is_no_number};
use serde_json::{Value, json};

use crate::json;

/// The newest first: what is answered to a client that asks for a version not known here.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
    Dimension puts views of a STEP part on a sheet and dimensions them to the standards. \
    Typical order: new_drawing, import_model, add_standard_views, list_features (to get feature ids), then the add_*_dimension tools, hole callouts, notes and set_title_block. \
    Dimensions are attached to feature ids, never to raw coordinates, and are placed automatically outside the part outline. \
    After every few additions call check_drawing and fix each error it lists, and look at render_preview (zoom with 'around' or 'region') to judge the result yourself. \
    Before choosing dimensions, read get_guide(topic='dimensioning') for what each kind of part and feature needs, and get_guide(topic='standards') for symbols, tolerances, fits and geometric tolerances. \
    list_templates shows saved sheet set-ups (paper, standard, title block, notes); new_drawing(template=...) starts from one, save_template keeps the open drawing's set-up. \
    A part exported from Fusion with its hand-over file brings its threads, material and part number along: call handoff_details after import_model, and see get_guide(topic='fusion') for how such a file is written. \
    Start with the rule book: find_rule gives each drafting rule in plain words with the tools that draw it, the check that enforces it and the page it comes from; show_rule_example shows it drawn, with the tool calls. \
    When a rule matters or you are unsure how something is drawn, look it up: search_standards finds the passage in the library, read_standard gives the section, show_figure shows the figure. \
    The library holds Dimension's own manual, free government documents, and whatever standards or company rules the person added. Where one of theirs and the manual differ, follow theirs, and say which one you used. If neither covers a case, say so and ask; never quote a standard you have not read here. \
    Once everything is on the drawing, call tidy_drawing: it spaces the views evenly, moves whatever is too close or crosses something, and repairs what the rules find as far as nothing has to be decided about the part. Then deal with what it lists under 'left'. \
    When a new drawing is complete and no place was chosen by hand, call lay_out_drawing in place of tidy_drawing: it also plans the places of everything on a sheet together, and keeps the better of the two results. It can take a minute or two. \
    A cramped sheet gets smaller views, not a larger sheet: the sheet size is the person's choice. A view that carries too many dimensions is drawn twice at the same scale with repeat_view. \
    check_drawing also reports features that still have no size or position (check_coverage lists them alone). Fix what the rules report; do not judge an error away by looking at the picture. \
    When the drawing is finished and check_drawing is clean, save_drawing, call open_for_review and ask the person to review it: it opens in the Dimension window, where they drag a box or circle over things, or click them, and write notes. \
    When they say they have marked it, call list_markups, look with render_preview(markups=true), make each correction, run check_drawing again, reply_markup on each mark with what was done, and save_drawing so the window shows the answers. \
    If a note is unclear or cannot be done as asked, ask_markup and put the same question to the person in chat; never guess. \
    See get_guide(topic='review'). \
    Finish with save_drawing and export_drawing; do not export the final files while a review mark is open unless the person asks. \
    Lengths in tool results are millimetres.";

const INVALID_REQUEST: i32 = -32600;
const NO_SUCH_METHOD: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const PARSE_ERROR: i32 = -32700;

/// Where messages go: answers, and progress reports while a call is running.
type Out = Arc<Mutex<dyn Write + Send>>;

fn send(out: &Out, message: &Value) -> io::Result<()> {
    let mut out = out.lock().unwrap_or_else(PoisonError::into_inner);
    out.write_all((json::line(message) + "\n").as_bytes())?;
    out.flush()
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// A request that is no request.
fn invalid() -> Value {
    error(&Value::Null, INVALID_REQUEST, "Invalid request.")
}

struct Server {
    session: Session,
    out: Out,
}

/// Answers what comes in, line by line, until the input ends.
pub fn serve(kit: Arc<Kit>, allowed: &[PathBuf], mut input: impl BufRead, out: impl Write + Send + 'static) -> io::Result<()> {
    let mut server = Server { session: Session::new(kit, allowed), out: Arc::new(Mutex::new(out)) };
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line)? > 0 {
        if !line.trim_ascii().is_empty()
            && let Some(answer) = server.answer_line(line.trim_ascii())
        {
            send(&server.out, &answer)?;
        }
        line.clear();
    }
    Ok(())
}

impl Server {
    fn answer_line(&mut self, line: &[u8]) -> Option<Value> {
        match json::read(line) {
            None => Some(error(&Value::Null, PARSE_ERROR, "Parse error: each message must be one line of JSON.")),
            Some(Value::Array(batch)) if batch.is_empty() => Some(invalid()),
            Some(Value::Array(batch)) => {
                let answers: Vec<_> = batch.iter().filter_map(|one| self.answer(one)).collect();
                (!answers.is_empty()).then(|| answers.into())
            }
            Some(one) => self.answer(&one),
        }
    }

    /// Answers one message. A notification has no answer.
    fn answer(&mut self, message: &Value) -> Option<Value> {
        let Value::Object(message) = message else { return Some(invalid()) };
        let id = message.get("id").unwrap_or(&Value::Null);
        if !(id.is_null() || id.is_string() || id.is_number()) || is_no_number(id).is_some() {
            return Some(error(&Value::Null, INVALID_REQUEST, "Invalid request: the id must be a string or a number."));
        }
        // Without a method it is the response to something we never asked.
        let method = message.get("method").filter(|m| !m.is_null())?;
        if !message.contains_key("id") {
            return None; // notifications/initialized, notifications/cancelled, ...
        }
        let Some(method) = method.as_str() else {
            return Some(error(id, INVALID_REQUEST, "Invalid request: the method must be a string."));
        };
        let nothing = Map::new();
        let params = match message.get("params") {
            None | Some(Value::Null) => &nothing,
            Some(Value::Object(params)) => params,
            Some(_) => return Some(error(id, INVALID_PARAMS, "Invalid params: params must be an object.")),
        };
        let result = match method {
            "initialize" => initialize(params, self.session.standards.has_added()),
            "ping" => json!({}),
            "tools/list" => json!({"tools": tool_list()}),
            "resources/list" => json!({"resources": []}),
            "prompts/list" => json!({"prompts": []}),
            "resources/templates/list" => json!({"resourceTemplates": []}),
            "tools/call" => match self.call(params) {
                Some(result) => result,
                None => return Some(error(id, INVALID_PARAMS, "Invalid params: name must be a string and arguments an object.")),
            },
            _ => return Some(error(id, NO_SUCH_METHOD, &format!("Method not found: {method}"))),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    /// Carries out a tool. None when the parameters are not those of a call.
    fn call(&mut self, params: &Map) -> Option<Value> {
        let name = params.get("name").map_or(Some(""), Value::as_str)?;
        let arguments = match params.get("arguments").filter(|a| truthy(a)) {
            None => Map::new(),
            Some(given) => given.as_object()?.clone(),
        };
        let token = params.get("_meta").and_then(|meta| meta.get("progressToken")).filter(|token| !token.is_null()).cloned();
        progress::reset();
        // The client asked to be told how a long call is getting on.
        progress::set_listener(token.map(|token| {
            let out = self.out.clone();
            let tell = move |n: u64, text: &str| {
                let report = json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": token, "progress": n, "message": text}});
                // A client that is gone is noticed when the answer is sent.
                send(&out, &report).ok();
            };
            Arc::new(tell) as _
        }));
        let done = self.session.call(name, arguments);
        progress::set_listener(None);
        Some(match done {
            Ok(answer) => {
                let mut content = vec![json!({"type": "text", "text": json::line(&answer.values)})];
                content.extend(answer.picture.map(|bytes| {
                    let kind = if bytes.starts_with(b"\xff\xd8") { "image/jpeg" } else { "image/png" };
                    json!({"type": "image", "data": STANDARD.encode(bytes), "mimeType": kind})
                }));
                json!({"content": content, "isError": false})
            }
            Err(why) => json!({"content": [{"type": "text", "text": why.0}], "isError": true}),
        })
    }
}

/// `any_added`: the person has put documents of their own into the library.
fn initialize(params: &Map, any_added: bool) -> Value {
    let wanted = params.get("protocolVersion").and_then(Value::as_str);
    let version = PROTOCOLS.into_iter().find(|known| wanted == Some(known)).unwrap_or(PROTOCOLS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "dimension", "title": "Dimension", "version": env!("CARGO_PKG_VERSION")},
        "instructions": if any_added { INSTRUCTIONS.to_owned() } else { format!("{INSTRUCTIONS} {NONE_ADDED}") },
    })
}

pub fn tool_list() -> Vec<Value> {
    let entry = |t: &dimension_tools::Tool| json!({"name": t.name, "description": t.description, "inputSchema": t.schema(), "annotations": {"readOnlyHint": t.read_only, "openWorldHint": false}});
    TOOLS.iter().map(entry).collect()
}
