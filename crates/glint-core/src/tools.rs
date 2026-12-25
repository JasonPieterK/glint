//! Tool schemas the model sees, and the parser from a tool call to a `Command`.
use crate::commands::{Command, Target};
use crate::desktop::Dir;
use glint_ai::{Message, Tool, ToolCall};
use serde_json::{Value, json};

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Tool {
    Tool {
        name: name.into(),
        description: description.into(),
        parameters: json!({ "type": "object", "properties": properties, "required": required }),
    }
}

fn aim() -> Value {
    // The system prompt explains these once: four tools share this schema.
    json!({
        "target": { "type": "string" },
        "number": { "type": "integer" },
        "x": { "type": "integer" },
        "y": { "type": "integer" }
    })
}

pub fn tool_list() -> Vec<Tool> {
    vec![
        tool("screenshot", "Look at the screen again.", json!({}), &[]),
        tool(
            "zoom",
            "Look closely at part of the screen, on a 0 to 1000 grid.",
            json!({
                "x": { "type": "integer" },
                "y": { "type": "integer" },
                "w": { "type": "integer" },
                "h": { "type": "integer" }
            }),
            &["x", "y", "w", "h"],
        ),
        tool("click", "Click or press a control.", aim(), &[]),
        tool(
            "point",
            "Only when the user asks where something is. It does not click.",
            aim(),
            &[],
        ),
        tool("double_click", "Double-click a control.", aim(), &[]),
        tool("right_click", "Right-click a control.", aim(), &[]),
        tool(
            "type_text",
            "Type text into the focused field.",
            json!({ "text": { "type": "string" } }),
            &["text"],
        ),
        tool(
            "press_key",
            "Press one key or chord, for example enter, ctrl+l or alt+tab.",
            json!({ "keys": { "type": "string" } }),
            &["keys"],
        ),
        tool(
            "scroll",
            "Scroll the front window.",
            json!({
                "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                "amount": { "type": "integer" }
            }),
            &["direction"],
        ),
        tool(
            "open_app",
            "Start a program or open a folder by name. Use this to start a program, not click.",
            json!({ "name": { "type": "string" } }),
            &["name"],
        ),
        tool(
            "open_url",
            "Open an https address in the browser.",
            json!({ "url": { "type": "string" } }),
            &["url"],
        ),
        tool(
            "wait",
            "Wait for the screen to change.",
            json!({ "ms": { "type": "integer" } }),
            &["ms"],
        ),
        tool(
            "ask_user",
            "Ask the user a short question when you need information.",
            json!({ "question": { "type": "string" } }),
            &["question"],
        ),
        tool(
            "done",
            "Finish. Say in one or two sentences what you did or found.",
            json!({ "summary": { "type": "string" } }),
            &["summary"],
        ),
    ]
}

/// The tool that carries many steps in one call.
pub const STEPS: &str = "steps";
/// A fact the model writes down. It stays in the history when the pictures are gone.
pub const NOTE: &str = "note";

/// `tool_list` as one tool with a list of steps. Some models send one call per reply, whatever the
/// prompt says, and then every click costs a round trip.
pub fn packed(pixels: bool) -> Tool {
    let mut names: Vec<String> = tool_list().into_iter().map(|t| t.name).collect();
    names.push(NOTE.into());
    let mut props = json!({ "do": { "type": "string", "enum": names } });
    for t in tool_list() {
        for (k, v) in t.parameters["properties"].as_object().into_iter().flatten() {
            props[k] = v.clone();
        }
    }
    let unit = match pixels {
        true => "in pixels of the screenshot",
        false => "0 to 1000 across the screenshot, not pixels",
    };
    for k in ["x", "y", "w", "h"] {
        props[k] = json!({ "type": "integer", "description": unit });
    }
    let what = "Run steps in order. Each step has do and the fields it needs. \
        click, double_click, right_click, point: target, the name from the list. If the list has that name more than once: number, \
        from the list that you saw last, not the row in the picture. Only for something that is not in the list: x and y. \
        type_text: text, into the focused field. press_key: keys, for example enter, ctrl+l. \
        scroll: direction, amount. open_app: name. open_url: url. wait: ms, until the screen changes. \
        zoom: x, y, w, h, a closer picture. screenshot: a new picture. \
        note: text, a fact from the screen that you need later. \
        ask_user: question. done: summary, the result in one or two sentences.";
    let item = json!({ "type": "object", "properties": props, "required": ["do"] });
    let list = json!({ "steps": { "type": "array", "items": item } });
    tool(STEPS, what, list, &["steps"])
}

/// Positions in pixels of a screenshot of this size, turned into the 0 to 1000 grid.
pub fn to_grid(args: &Value, (width, height): (i32, i32)) -> Value {
    let mut args = args.clone();
    for (k, size) in [("x", width), ("w", width), ("y", height), ("h", height)] {
        if let Some(n) = args.get(k).and_then(Value::as_f64) {
            args[k] = json!((n * 1000.0 / f64::from(size.max(1))).round());
        }
    }
    args
}

/// The single calls in a `steps` call. Any other call stays as it is.
pub fn unpack(call: ToolCall) -> Vec<ToolCall> {
    let steps = match (call.name.as_str(), call.arguments["steps"].as_array()) {
        (STEPS, Some(steps)) if !steps.is_empty() => steps,
        _ => return vec![call],
    };
    let one = |(n, step): (usize, &Value)| {
        let mut arguments = step.clone();
        let name = arguments
            .as_object_mut()
            .and_then(|o| o.remove("do"))
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        ToolCall {
            id: format!("{}{MARK}{n}", call.id),
            name,
            arguments,
            extra: call.extra.clone(),
        }
    };
    steps.iter().enumerate().map(one).collect()
}

/// Between the id of a `steps` call and the number of the step.
const MARK: &str = "#step";

/// Undo `unpack` for the history: one call and one result for the steps that ran.
pub fn pack(calls: Vec<ToolCall>, results: Vec<Message>) -> (Vec<ToolCall>, Vec<Message>) {
    let (mut out, mut said): (Vec<ToolCall>, Vec<Message>) = (vec![], vec![]);
    for (call, result) in calls.into_iter().zip(results) {
        let Some((id, n)) = call.id.split_once(MARK) else {
            out.push(call);
            said.push(result);
            continue;
        };
        let mut step = call.arguments.clone();
        step["do"] = json!(call.name);
        let line = format!("{}. {}", n.parse::<usize>().unwrap_or(0) + 1, result.text);
        match (out.last_mut(), said.last_mut()) {
            (Some(c), Some(m)) if c.id == id => {
                if let Some(steps) = c.arguments["steps"].as_array_mut() {
                    steps.push(step);
                }
                m.text.push_str(&format!("\n{line}"));
            }
            _ => {
                said.push(Message::tool(id, line));
                out.push(ToolCall {
                    id: id.into(),
                    name: STEPS.into(),
                    arguments: json!({ "steps": [step] }),
                    extra: call.extra.clone(),
                });
            }
        }
    }
    (out, said)
}

fn int(a: &Value, k: &str) -> Option<i32> {
    a.get(k).and_then(Value::as_f64).map(|n| n.round() as i32)
}

fn text<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a.get(k)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing {k}."))
}

fn grid(n: i32) -> Result<i32, String> {
    (0..=1000)
        .contains(&n)
        .then_some(n)
        .ok_or_else(|| "Position must be 0 to 1000.".to_string())
}

fn target(a: &Value) -> Result<Target, String> {
    if let Some(n) = a.get("number").and_then(Value::as_u64).filter(|n| *n > 0) {
        return Ok(Target::Number(n as u32));
    }
    if let Ok(t) = text(a, "target") {
        // a model can copy the role from the list: "Title [Edit]", "Sound [CheckBox, on]"
        let name = match t.strip_suffix(']').and_then(|t| t.rsplit_once(" [")) {
            Some((name, role))
                if role
                    .split(", ")
                    .all(|w| !w.is_empty() && w.chars().all(char::is_alphabetic)) =>
            {
                name
            }
            _ => t,
        };
        return Ok(Target::Name(name.to_string()));
    }
    match (int(a, "x"), int(a, "y")) {
        (Some(x), Some(y)) => Ok(Target::Pos(grid(x)?, grid(y)?)),
        _ => Err("Give target, number, or x and y.".into()),
    }
}

/// Chord spellings that models use, mapped to the ones the desktop accepts.
fn chord(raw: &str) -> Result<String, String> {
    let parts: Vec<String> = raw
        .to_lowercase()
        .split('+')
        .map(|p| {
            let p = p.trim();
            match p {
                "control" => "ctrl",
                "return" => "enter",
                "esc" => "escape",
                "win" | "windows" | "super" | "cmd" | "command" => "meta",
                "option" => "alt",
                "del" => "delete",
                "spacebar" => "space",
                other => other,
            }
            .to_string()
        })
        .collect();
    if parts.is_empty() || parts.len() > 5 || parts.iter().any(|p| p.is_empty() || p.len() > 12) {
        return Err("Invalid key chord.".into());
    }
    Ok(parts.join("+"))
}

/// A model names a program or one of the fixed pages of `catalog`, never a path or URI.
fn plain_app_name(name: &str) -> bool {
    use crate::catalog::{SETTINGS, TOOLS};
    !name.contains([':', '\\', '/'])
        || name == "ms-settings:"
        || name
            .strip_prefix("ms-settings:")
            .is_some_and(|p| SETTINGS.iter().any(|e| e.0 == p))
        || TOOLS.iter().any(|e| e.0 == name)
}

/// Turn a model tool call into a command. `done` and `ask_user` are not commands.
pub fn parse_call(name: &str, a: &Value) -> Result<Command, String> {
    Ok(match name {
        "screenshot" => Command::Screenshot,
        "zoom" => {
            let (x, y, w, h) = (int(a, "x"), int(a, "y"), int(a, "w"), int(a, "h"));
            let (Some(x), Some(y), Some(w), Some(h)) = (x, y, w, h) else {
                return Err("Zoom needs x, y, w and h.".into());
            };
            if w < 1 || h < 1 || grid(x)? + w > 1000 || grid(y)? + h > 1000 {
                return Err("Zoom area is outside the screen.".into());
            }
            Command::Zoom { x, y, w, h }
        }
        "point" => Command::Point(target(a)?),
        "click" => Command::Click(target(a)?),
        "double_click" => Command::DoubleClick(target(a)?),
        "right_click" => Command::RightClick(target(a)?),
        "type_text" => {
            let t = a
                .get("text")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty() && t.len() <= 5000);
            Command::Type(t.ok_or("Invalid text.")?.to_string())
        }
        "press_key" => Command::Press(chord(text(a, "keys")?)?),
        "scroll" => {
            let dir = Dir::parse(text(a, "direction")?)
                .ok_or("Direction must be up, down, left or right.")?;
            let amount = int(a, "amount")
                .unwrap_or(crate::commands::DEFAULT_SCROLL)
                .clamp(1, 50);
            Command::Scroll { dir, amount }
        }
        "open_app" => {
            let name = text(a, "name")?;
            if !plain_app_name(name) {
                return Err("Glint does not open a path or address as an app.".into());
            }
            Command::Open(name.to_string())
        }
        "open_url" => {
            let u = text(a, "url")?;
            if !u.starts_with("https://") && !u.starts_with("http://") {
                return Err("Use an http or https address.".into());
            }
            Command::OpenUrl(u.to_string())
        }
        "wait" => Command::Wait(int(a, "ms").unwrap_or(1000).clamp(100, 10_000) as u64),
        other => return Err(format!("Unknown tool {other}.")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_schema() {
        let tools = tool_list();
        assert_eq!(tools.len(), 14);
        assert!(tools.iter().all(|t| t.parameters["type"] == "object"));
    }

    #[test]
    fn pixels_become_grid_positions() {
        let args = to_grid(&json!({ "x": 640, "y": 180, "number": 3 }), (1280, 720));
        assert_eq!(args, json!({ "x": 500.0, "y": 250.0, "number": 3 }));
        assert_eq!(
            parse_call(
                "click",
                &to_grid(&json!({ "x": 640, "y": 180 }), (1280, 720))
            ),
            Ok(Command::Click(Target::Pos(500, 250)))
        );
    }

    #[test]
    fn steps_unpack_and_pack() {
        let call = ToolCall {
            id: "a".into(),
            name: STEPS.into(),
            arguments: json!({ "steps": [
                { "do": "click", "number": 4 },
                { "do": "type_text", "text": "x" },
            ] }),
            extra: None,
        };
        let one = unpack(call.clone());
        assert_eq!(one.len(), 2);
        assert_eq!(
            parse_call(&one[0].name, &one[0].arguments),
            Ok(Command::Click(Target::Number(4)))
        );
        let said = one
            .iter()
            .map(|c| Message::tool(c.id.clone(), "ok"))
            .collect();
        let (calls, results) = pack(one, said);
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (&calls[0].id, &calls[0].arguments),
            (&call.id, &call.arguments)
        );
        assert_eq!(results[0].tool_call_id.as_deref(), Some("a"));
        assert_eq!(results[0].text, "1. ok\n2. ok");
        // the model sees every tool and every field in the one schema
        let schema = packed(true).parameters["properties"]["steps"]["items"].clone();
        for t in tool_list() {
            let all = schema["properties"]["do"]["enum"].as_array().unwrap();
            assert!(all.contains(&json!(t.name)));
            for k in t.parameters["properties"].as_object().unwrap().keys() {
                assert!(schema["properties"][k].is_object(), "{k}");
            }
        }
    }

    #[test]
    fn parse_calls() {
        assert_eq!(
            parse_call("click", &json!({ "target": "Save" })),
            Ok(Command::Click(Target::Name("Save".into())))
        );
        assert_eq!(
            parse_call("click", &json!({ "number": 4 })),
            Ok(Command::Click(Target::Number(4)))
        );
        assert_eq!(
            parse_call("click", &json!({ "target": "Start time [Edit]" })),
            Ok(Command::Click(Target::Name("Start time".into())))
        );
        assert_eq!(
            parse_call("click", &json!({ "target": "Sound [CheckBox, on]" })),
            Ok(Command::Click(Target::Name("Sound".into())))
        );
        assert!(parse_call("click", &json!({})).is_err());
        assert!(parse_call("click", &json!({ "x": 2000, "y": 1 })).is_err());
        assert_eq!(
            parse_call("press_key", &json!({ "keys": "Control+Return" })),
            Ok(Command::Press("ctrl+enter".into()))
        );
        assert!(parse_call("open_url", &json!({ "url": "file:///c:/x" })).is_err());
        assert!(parse_call("zoom", &json!({ "x": 900, "y": 0, "w": 200, "h": 10 })).is_err());
        assert!(parse_call("nope", &json!({})).is_err());
        let open = |n: &str| parse_call("open_app", &json!({ "name": n })).is_ok();
        for n in [
            "notepad",
            "cmd.exe",
            "ms-settings:",
            "ms-settings:display",
            "shell:downloads",
        ] {
            assert!(open(n), "{n}");
        }
        for n in [
            "C:\\x.exe",
            "..\\x",
            "//host/x",
            "https://a.com",
            "file:x",
            "ms-msdt:x",
            "shell:startup",
            "ms-settings:x",
        ] {
            assert!(!open(n), "{n}");
        }
    }
}
