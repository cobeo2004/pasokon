use serde_json::json;

use super::support::{CountingProxy, desk};

const CALLS: [(&str, &str); 35] = [
    ("space_list", "{}"),
    ("space_info", "{}"),
    ("request_human_takeover", "{ reason: '' }"),
    ("takeover_status", "{ waitSeconds: 0 }"),
    ("get_screen_size", "{}"),
    ("screenshot", "{}"),
    ("get_desktop_state", "{}"),
    ("get_accessibility_tree", "{ windowId: '1:w1' }"),
    ("list_windows", "{}"),
    ("list_apps", "{}"),
    ("launch_app", "{ name: 'x' }"),
    ("focus_window", "{ windowId: '1:w1' }"),
    (
        "set_window_frame",
        "{ windowId: '1:w1', x: 1, y: 1, width: 100, height: 100 }",
    ),
    ("click", "{ x: 1, y: 1 }"),
    ("move_mouse", "{ x: 1, y: 1 }"),
    ("drag", "{ fromX: 0, fromY: 0, toX: 10, toY: 0 }"),
    ("scroll", "{ x: 1, y: 1, dx: 0, dy: 1 }"),
    ("type_text", "{ text: 'a' }"),
    ("press_key", "{ key: 'a' }"),
    ("exec", "{ command: 'true' }"),
    ("browser_open", "{ url: 'https://example.test' }"),
    ("browser_state", "{}"),
    ("browser_click", "{ selector: '#a' }"),
    ("browser_type", "{ selector: '#a', text: 'a' }"),
    ("browser_eval", "{ script: '1' }"),
    ("fs_read", "{ path: '/a' }"),
    ("fs_write", "{ path: '/a', content: 'a' }"),
    ("fs_copy_in", "{ from: '/tmp/no-such', to: '/a' }"),
    ("fs_copy_out", "{ from: '/a', to: '/tmp/no-such-out' }"),
    ("fs_list", "{ path: '/' }"),
    ("project_sync", "{}"),
    ("project_setup", "{}"),
    ("project_start", "{}"),
    ("project_status", "{}"),
    ("project_stop", "{}"),
];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pasokon_has_every_tool_in_camel_case_plus_attach_image() {
    let desk = desk().await;
    let value = desk.json("return Object.keys(pasokon);", 5).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    let keys: Vec<String> = value["result"]
        .as_array()
        .expect("keys array")
        .iter()
        .map(|item| item.as_str().expect("key").to_string())
        .collect();
    let mut expected: Vec<String> = pasokon::catalog::table()
        .iter()
        .map(|info| pasokon::catalog::camel_case(info.name))
        .collect();
    expected.push("attachImage".to_string());
    assert_eq!(keys, expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_tool_can_be_called_and_reaches_the_daemon() {
    let desk = desk().await;
    let proxy = CountingProxy::start(desk.h.port(), std::time::Duration::ZERO).await;
    let mut script = String::from("const results = [];\n");
    for (name, args) in CALLS {
        let camel = pasokon::catalog::camel_case(name);
        script.push_str(&format!(
            "try {{ await pasokon.{camel}({args}); results.push('ok'); }} catch (error) {{ results.push(error.code); }}\n"
        ));
    }
    script.push_str("return results.length;\n");
    let value = desk.json_at(proxy.port, &script, 15).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["callsMade"], json!(35), "{value}");
    let paths = proxy.paths();
    for info in pasokon::catalog::table() {
        let wanted = format!("/v1/agent/tools/{}", info.name);
        assert!(
            paths.iter().any(|path| path == &wanted),
            "{} did not reach the daemon: {paths:?}",
            info.name
        );
    }
}
