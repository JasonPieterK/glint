//! Tool schemas the model sees, and the parser from a tool call to a `Command`.
use crate::commands::{Command, Target};
use crate::desktop::Dir;
use glint_ai::Tool;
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
        return Ok(Target::Name(t.to_string()));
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
    fn parse_calls() {
        assert_eq!(
            parse_call("click", &json!({ "target": "Save" })),
            Ok(Command::Click(Target::Name("Save".into())))
        );
        assert_eq!(
            parse_call("click", &json!({ "number": 4 })),
            Ok(Command::Click(Target::Number(4)))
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
