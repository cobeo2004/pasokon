use serde_json::Value;

/// Every tool whose successful answer is checked against the catalog result type.
const CHECKED: [&str; 34] = [
    "space_list",
    "space_info",
    "takeover_status",
    "get_screen_size",
    "screenshot",
    "get_desktop_state",
    "get_accessibility_tree",
    "list_windows",
    "list_apps",
    "launch_app",
    "focus_window",
    "set_window_frame",
    "click",
    "move_mouse",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "exec",
    "browser_open",
    "browser_state",
    "browser_click",
    "browser_type",
    "browser_eval",
    "fs_read",
    "fs_write",
    "fs_copy_in",
    "fs_copy_out",
    "fs_list",
    "project_sync",
    "project_setup",
    "project_start",
    "project_status",
    "project_stop",
];

pub fn check_result(tool: &str, value: &Value) {
    let table = pasokon::catalog::table();
    let info = table
        .iter()
        .find(|info| info.name == tool)
        .unwrap_or_else(|| panic!("no catalog entry for {tool}"));
    let result_type = resolve_type(info.result, info.types);
    if let Some(item) = result_type.strip_suffix("[]") {
        let item = resolve_type(item, info.types);
        let array = value
            .as_array()
            .unwrap_or_else(|| panic!("{tool}: result is not an array: {value}"));
        for element in array {
            check_object(tool, &item, info.result, element);
        }
        return;
    }
    check_object(tool, &result_type, info.result, value);
}

fn check_object(tool: &str, result_type: &str, original: &str, value: &Value) {
    let alternatives = split_alternatives(result_type);
    let Some(actual) = value.as_object() else {
        panic!("{tool}: result is not an object: {value}");
    };
    for alternative in alternatives {
        let expected = parse_keys(alternative)
            .unwrap_or_else(|error| panic!("{tool}: cannot read result type {original}: {error}"));
        if matches(actual, &expected) {
            return;
        }
    }
    panic!(
        "{tool}: result keys {:?} do not match {original}",
        actual.keys().collect::<Vec<_>>()
    );
}

fn resolve_type(result: &str, types: &str) -> String {
    let name = result.trim();
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        || name.is_empty()
    {
        return result.to_string();
    }
    for line in types.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("type ") else {
            continue;
        };
        let Some((declared, definition)) = rest.split_once(" = ") else {
            continue;
        };
        if declared.trim() == name {
            return definition.trim().to_string();
        }
    }
    result.to_string()
}

fn split_alternatives(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

struct ExpectedKey {
    name: String,
    optional: bool,
}

fn parse_keys(text: &str) -> Result<Vec<ExpectedKey>, String> {
    let text = text.trim();
    let Some(inner) = text
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return Err(format!("not an object type: {text}"));
    };
    let mut keys = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut pieces = Vec::new();
    for (index, ch) in inner.char_indices() {
        match ch {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => {
                pieces.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    pieces.push(&inner[start..]);
    for piece in pieces {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let (name, rest) = piece
            .split_once(':')
            .ok_or_else(|| format!("missing colon in {piece}"))?;
        let name = name.trim();
        let (name, optional) = match name.strip_suffix('?') {
            Some(name) => (name.trim(), true),
            None => (name, false),
        };
        if rest.trim().is_empty() {
            return Err(format!("missing type in {piece}"));
        }
        keys.push(ExpectedKey {
            name: name.to_string(),
            optional,
        });
    }
    Ok(keys)
}

fn matches(actual: &serde_json::Map<String, Value>, expected: &[ExpectedKey]) -> bool {
    for key in expected {
        let present = actual.contains_key(&key.name);
        if !key.optional && !present {
            return false;
        }
    }
    actual.keys().all(|name| {
        expected
            .iter()
            .any(|key| key.name.as_str() == name.as_str())
    })
}

#[test]
fn checked_list_is_the_whole_table_but_request_human_takeover() {
    let table = pasokon::catalog::table();
    let names: Vec<&str> = table
        .iter()
        .map(|info| info.name)
        .filter(|name| *name != "request_human_takeover")
        .collect();
    assert_eq!(names, CHECKED);
}
