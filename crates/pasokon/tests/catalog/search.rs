use pasokon::catalog::{self, Answer};
use serde_json::{Value, json};

fn answer_json(answer: Answer) -> Value {
    serde_json::to_value(answer).expect("answer JSON")
}

fn tool_names(answer: &Answer) -> Vec<&'static str> {
    match answer {
        Answer::Search { tools, .. } => tools.iter().map(|tool| tool.name).collect(),
        Answer::List { .. } | Answer::Tool(_) => panic!("not a search answer"),
    }
}

fn search(query: &str, category: Option<&str>, schema: bool) -> Answer {
    catalog::search(query, category, schema).expect("search works")
}

#[test]
fn list_groups_every_tool_in_table_order() {
    let value = answer_json(catalog::list());
    assert_eq!(
        value,
        json!({"categories": [
            {"name": "control", "tools": ["space_list", "space_info", "request_human_takeover", "takeover_status"]},
            {"name": "look", "tools": ["get_screen_size", "screenshot", "get_desktop_state", "get_accessibility_tree"]},
            {"name": "apps", "tools": ["list_windows", "list_apps", "launch_app", "focus_window", "set_window_frame"]},
            {"name": "input", "tools": ["click", "move_mouse", "drag", "scroll", "type_text", "press_key"]},
            {"name": "command", "tools": ["exec"]},
            {"name": "browser", "tools": ["browser_open", "browser_state", "browser_click", "browser_type", "browser_eval"]},
            {"name": "files", "tools": ["fs_read", "fs_write", "fs_copy_in", "fs_copy_out", "fs_list"]},
            {"name": "project", "tools": ["project_sync", "project_setup", "project_start", "project_status", "project_stop"]}
        ]})
    );
}

#[test]
fn blank_queries_list_or_filter_by_category() {
    assert_eq!(
        answer_json(search("", None, false)),
        answer_json(catalog::list())
    );
    assert_eq!(
        answer_json(search("   ", None, false)),
        answer_json(catalog::list())
    );
    for category in [
        "control", "look", "apps", "input", "command", "browser", "files", "project",
    ] {
        let answer = search("", Some(category), false);
        let value = answer_json(answer);
        let expected: Vec<&str> = catalog::table()
            .iter()
            .filter(|info| info.category.name() == category)
            .map(|info| info.name)
            .collect();
        let tools = value["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), expected.len());
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("name"))
            .collect();
        assert_eq!(names, expected);
        for tool in tools {
            assert_eq!(tool["category"], category);
        }
    }
}

#[test]
fn search_ranks_the_expected_tools_first() {
    let click = tool_names(&search("click", None, false));
    assert_eq!(click.first().copied(), Some("click"));
    assert_eq!(click.get(1).copied(), Some("browser_click"));

    let picture = tool_names(&search("take a picture of the screen", None, false));
    assert_eq!(picture.first().copied(), Some("screenshot"));

    let copy = tool_names(&search("copy file", None, false));
    assert!(copy.contains(&"fs_copy_in"), "{copy:?}");
    assert!(copy.contains(&"fs_copy_out"), "{copy:?}");

    let browser_only = tool_names(&search("click", Some("browser"), false));
    assert_eq!(browser_only, vec!["browser_click"]);

    let browser_open = tool_names(&search("browserOpen", None, false));
    assert_eq!(browser_open.first().copied(), Some("browser_open"));
    let fs_read = tool_names(&search("fsRead", None, false));
    assert_eq!(fs_read.first().copied(), Some("fs_read"));
}

#[test]
fn nothing_found_lists_categories_and_limits_results_to_ten() {
    let value = answer_json(search("zzz", None, false));
    assert_eq!(value["tools"], json!([]));
    assert_eq!(
        value["categories"],
        answer_json(catalog::list())["categories"]
    );
    let many = search("s", None, false);
    assert_eq!(tool_names(&many).len(), 10);
}

#[test]
fn include_schema_and_describe_spellings() {
    let plain = answer_json(search("click", None, false));
    assert!(plain["tools"][0].get("schema").is_none());
    let with = answer_json(search("click", None, true));
    assert!(with["tools"][0]["schema"].is_object());
    assert!(with["tools"][0]["signature"].is_string());
    assert!(with["tools"][0]["description"].is_string());
    assert!(with["tools"][0]["example"].is_string());

    let a = answer_json(catalog::describe("browser_open").expect("snake"));
    let b = answer_json(catalog::describe("browser-open").expect("kebab"));
    let c = answer_json(catalog::describe("browserOpen").expect("camel"));
    assert_eq!(a, b);
    assert_eq!(a, c);
    assert_eq!(a["name"], "browser_open");
    assert!(a["schema"].is_object());
    assert!(a.get("tools").is_none());
}

#[test]
fn search_and_describe_errors_use_invalid_input() {
    let long = "a".repeat(201);
    let error = catalog::search(&long, None, false).err().expect("error");
    assert_eq!(error.code, pasokon_core::ErrorCode::InvalidInput);
    let error = catalog::search("click", Some("nope"), false)
        .err()
        .expect("error");
    assert_eq!(error.code, pasokon_core::ErrorCode::InvalidInput);
    assert_eq!(error.message, "There is no such category.");
    let error = catalog::describe("nope").err().expect("error");
    assert_eq!(error.code, pasokon_core::ErrorCode::InvalidInput);
    assert_eq!(error.message, "There is no such tool.");
}
