use std::io::{BufRead, Write};

use base64::Engine;
use serde_json::{Value, json};

use crate::{Session, Step};

/// Serves the app to one AI agent over the Model Context Protocol, one JSON message a line, until the input ends.
pub fn serve(session: &mut Session, name: &str, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(m) => answer(session, name, &m),
            Err(e) => Some(failure(&Value::Null, -32700, &format!("Not JSON: {e}"))),
        };
        if let Some(a) = answer {
            writeln!(output, "{a}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn failure(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn answer(session: &mut Session, name: &str, m: &Value) -> Option<Value> {
    // Without an id it is a notification, which gets no answer.
    let id = m.get("id")?;
    let ok = |result: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    match m["method"].as_str().unwrap_or_default() {
        "initialize" => ok(json!({
            "protocolVersion": m["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": name, "version": env!("CARGO_PKG_VERSION") },
            "instructions": "This is a running app without a window. Start with look. After do, read what changed. Run audit before you call a screen finished.",
        })),
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({ "tools": tools() })),
        "tools/call" => {
            let p = &m["params"];
            let result = call(session, p["name"].as_str().unwrap_or_default(), &p["arguments"]);
            ok(match result {
                Ok(content) => json!({ "content": content }),
                Err(e) => json!({ "content": [text(e)], "isError": true }),
            })
        }
        other => Some(failure(id, -32601, &format!("There is no method {other}."))),
    }
}

fn text(s: impl Into<String>) -> Value {
    json!({ "type": "text", "text": s.into() })
}

fn tools() -> Value {
    let none = json!({ "type": "object", "properties": {} });
    json!([
        {
            "name": "look",
            "description": "The screen as text: every element with its role, name, reference (@…), key (#…), place and size, and state.",
            "inputSchema": none,
        },
        {
            "name": "do",
            "description": "Does steps in order and says what changed on screen. Steps: click button \"Save\" · right-click #file · middle-click #tab · double-click #chat · hover #save · point #chart 120 40 (the pointer, in pixels from its upper left corner) · click-at #page 120 40 (presses there) · drag #handle 40 0 (pixels right and down) · put #volume = 30 (a slider) · drop #photos = a.png · hear voice = hello.wav (into the app's microphone, by the key it listens with) · locate 52.52 13.4 (answers where the user is; or refused, failed) · files a.png (answers the app's file question) · choose File > Save (the menu bar) · tray Settings… (the tray icon's menu) · window settings (or main) · show (a hidden window) · alt (a menu bar that waits) · close · quit · fill #name = Ada · type hello · key primary+k · scroll #list 300 · wait 0.5 · set size 375x812, dark, touch, text 1.5, language tr, pseudo, rtl (or: no dark). Elements are given as a reference (@k3f9ab), a key (#save), a name (\"Save\") or a role and a name (button \"Save\"). Stops at the first step that fails.",
            "inputSchema": { "type": "object", "properties": { "steps": { "type": "array", "items": { "type": "string" } } }, "required": ["steps"] },
        },
        {
            "name": "picture",
            "description": "A picture of the screen. Anything secret is covered. Use look for text and places, and this for how it looks. With everywhere it is one picture of the screen on phone, tablet and computer sizes, each also dark, with large text, translated and right to left, with the number of problems found in each.",
            "inputSchema": { "type": "object", "properties": { "everywhere": { "type": "boolean" } } },
        },
        {
            "name": "audit",
            "description": "Finds cut-off text, low contrast, targets that are too small, missing names, overlaps and things outside the window, with the line of code each comes from. With everywhere it checks phone, tablet and computer sizes, each also dark, with large text, translated and right to left.",
            "inputSchema": { "type": "object", "properties": { "everywhere": { "type": "boolean" } } },
        },
        {
            "name": "source",
            "description": "The elements at a point of the screen, or one element, with the file and line that made each.",
            "inputSchema": { "type": "object", "properties": { "x": { "type": "number" }, "y": { "type": "number" }, "element": { "type": "string" } } },
        },
        {
            "name": "as_test",
            "description": "The steps done so far as a Rust test, to keep in the project.",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } } },
        },
    ])
}

fn call(s: &mut Session, name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "look" => Ok(vec![text(s.look())]),
        "do" => {
            let steps = args["steps"].as_array().ok_or("Give steps, a list of lines like click #save.")?;
            // All are read first, so a typing mistake in the last doesn't leave the first ones done.
            let steps: Vec<Step> = steps.iter().map(|l| Step::parse(l.as_str().unwrap_or_default())).collect::<Result<_, _>>()?;
            let mut failed = None;
            for step in steps {
                let said = step.to_string();
                if let Err(e) = s.run(step) {
                    failed = Some(format!("Stopped at {said}: {e}"));
                    break;
                }
            }
            let changes: Vec<String> = s.changes().iter().map(ToString::to_string).collect();
            let changes = if changes.is_empty() { "Nothing on screen changed.".into() } else { changes.join("\n") };
            match failed {
                Some(f) => Err(format!("{f}\n\nBefore that:\n{changes}")),
                None => Ok(vec![text(changes)]),
            }
        }
        "picture" => {
            let data = base64::engine::general_purpose::STANDARD.encode(match args["everywhere"].as_bool() {
                Some(true) => crate::png(&s.overview()),
                _ => s.png(),
            });
            Ok(vec![json!({ "type": "image", "data": data, "mimeType": "image/png" })])
        }
        "audit" => {
            let lines: Vec<String> = if args["everywhere"].as_bool().unwrap_or(false) {
                s.audit_everywhere().iter().map(|e| format!("{} [{}]", e.finding, e.situations.join("; "))).collect()
            } else {
                s.audit().iter().map(ToString::to_string).collect()
            };
            Ok(vec![text(if lines.is_empty() { "No problems found.".into() } else { lines.join("\n") })])
        }
        "source" => {
            let found = match (args["element"].as_str(), args["x"].as_f64(), args["y"].as_f64()) {
                (Some(e), ..) => vec![s.find(e)?],
                (None, Some(x), Some(y)) => s.at(x, y),
                _ => return Err("Give x and y, or element.".into()),
            };
            let lines: Vec<String> = found.iter().map(|n| format!("{n} at {}", n.source)).collect();
            Ok(vec![text(if lines.is_empty() { "Nothing is there.".into() } else { lines.join("\n") })])
        }
        "as_test" => {
            let name = args["name"].as_str().unwrap_or("what_was_tried");
            let plain = !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !name.starts_with(|c: char| c.is_ascii_digit());
            if !plain {
                return Err("The name has to be a Rust function name, like saves_a_note.".into());
            }
            Ok(vec![text(s.as_test(name))])
        }
        other => Err(format!("There is no tool {other}.")),
    }
}
