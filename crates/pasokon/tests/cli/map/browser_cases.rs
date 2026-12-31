use serde_json::json;

use super::cases::Case;

const TAB: &str = "0123456789ABCDEF0123456789ABCDEF";

pub(super) fn browser_cases() -> Vec<Case> {
    vec![
        Case {
            command: "browser-open",
            tool: "browser_open",
            args: &["http://example.com/page", "--new-tab"],
            expected: json!({"url": "http://example.com/page", "newTab": true}),
        },
        Case {
            command: "browser-state",
            tool: "browser_state",
            args: &["--tab", TAB],
            expected: json!({"tabId": TAB}),
        },
        Case {
            command: "browser-click",
            tool: "browser_click",
            args: &[
                "--selector",
                "#go",
                "--tab",
                TAB,
                "--button",
                "right",
                "--count",
                "2",
            ],
            expected: json!({
                "selector": "#go",
                "tabId": TAB,
                "button": "right",
                "count": 2
            }),
        },
        Case {
            command: "browser-type",
            tool: "browser_type",
            args: &[
                "héllo",
                "--selector",
                "#field",
                "--tab",
                TAB,
                "--clear",
                "--submit",
            ],
            expected: json!({
                "text": "héllo",
                "selector": "#field",
                "tabId": TAB,
                "clear": true,
                "submit": true
            }),
        },
        Case {
            command: "browser-eval",
            tool: "browser_eval",
            args: &["1 + 1", "--tab", TAB],
            expected: json!({"script": "1 + 1", "tabId": TAB}),
        },
    ]
}
