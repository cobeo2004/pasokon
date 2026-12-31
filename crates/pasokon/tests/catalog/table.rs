use pasokon::catalog::{self, Answer};

const EXPECTED: [&str; 30] = [
    "space_list",
    "space_info",
    "request_human_takeover",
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
];

fn described(name: &str) -> catalog::ToolAnswer {
    match catalog::describe(name) {
        Ok(Answer::Tool(tool)) => tool,
        _ => panic!("describe({name}) did not return one tool"),
    }
}

fn camel_case(name: &str) -> String {
    let mut out = String::new();
    for (index, part) in name.split('_').enumerate() {
        if index == 0 {
            out.push_str(part);
        } else {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
        }
    }
    out
}

#[test]
fn names_are_unique_and_match_the_expected_list() {
    let table = catalog::table();
    let names: Vec<&str> = table.iter().map(|info| info.name).collect();
    assert_eq!(names, EXPECTED);
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "duplicate tool names");
}

#[test]
fn every_tool_converts_and_has_a_short_description_and_example() {
    for info in catalog::table() {
        assert!(
            info.description.chars().count() <= 120,
            "{} description is too long",
            info.name
        );
        assert!(
            !info.description.ends_with('.'),
            "{} description ends with a full stop",
            info.name
        );
        let prefix = format!("await pasokon.{}(", camel_case(info.name));
        assert!(
            info.example.starts_with(&prefix),
            "{} example is {}",
            info.name,
            info.example
        );
        assert!(
            !info.example.contains('\n'),
            "{} example is not one line",
            info.name
        );
        let tool = described(info.name);
        assert!(!tool.signature.is_empty(), "{} has no signature", info.name);
        assert!(!info.result.is_empty(), "{} has no result type", info.name);
    }
}
