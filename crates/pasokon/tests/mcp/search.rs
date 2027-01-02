use pasokon::catalog;
use serde_json::{Value, json};

use super::support::{Env, code};

const ARGUMENTS_MESSAGE: &str = "The arguments are query, category and includeSchema.";

fn text(response: &Value) -> String {
    let content = response["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{response}");
    content[0]["text"].as_str().expect("text").to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_query_lists_categories_with_camel_case_names() {
    let env = Env::new();
    let mut wire = code(&env, None).await;
    let response = wire.call_tool("search", json!({})).await;
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    let expected = concat!(
        "control: spaceList, spaceInfo, requestHumanTakeover, takeoverStatus\n",
        "look: getScreenSize, screenshot, getDesktopState, getAccessibilityTree\n",
        "apps: listWindows, listApps, launchApp, focusWindow, setWindowFrame\n",
        "input: click, moveMouse, drag, scroll, typeText, pressKey\n",
        "command: exec\n",
        "browser: browserOpen, browserState, browserClick, browserType, browserEval\n",
        "files: fsRead, fsWrite, fsCopyIn, fsCopyOut, fsList\n",
        "project: projectSync, projectSetup, projectStart, projectStatus, projectStop\n",
        "Search for a name to see its arguments."
    );
    assert_eq!(text(&response), expected);
    wire.close_stdin().await;
    let _ = wire.wait_exit(std::time::Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_category_nothing_found_and_schema() {
    let env = Env::new();
    let mut wire = code(&env, None).await;

    let shot = wire
        .call_tool("search", json!({"query": "screenshot"}))
        .await;
    assert_eq!(shot["result"]["isError"], json!(false));
    assert_eq!(
        text(&shot),
        concat!(
            "// Take a picture of the desktop screen as a JPEG image\n",
            "pasokon.screenshot(): Promise<{ image: string; mimeType: 'image/jpeg'; width: number; height: number }>\n",
            "// Example: await pasokon.screenshot()"
        )
    );

    let category = wire.call_tool("search", json!({"category": "input"})).await;
    let category_text = text(&category);
    for signature in [
        "pasokon.click(",
        "pasokon.moveMouse(",
        "pasokon.drag(",
        "pasokon.scroll(",
        "pasokon.typeText(",
        "pasokon.pressKey(",
    ] {
        assert!(
            category_text.contains(signature),
            "{signature}: {category_text}"
        );
    }
    assert!(!category_text.contains("control:"), "{category_text}");
    assert!(category_text.contains("\n\n// "), "{category_text}");

    let nothing = wire.call_tool("search", json!({"query": "zzz"})).await;
    let nothing_text = text(&nothing);
    assert!(
        nothing_text.starts_with("No tool matches. These exist:\ncontrol: spaceList"),
        "{nothing_text}"
    );
    assert!(
        nothing_text.ends_with("Search for a name to see its arguments."),
        "{nothing_text}"
    );

    let with_schema = wire
        .call_tool(
            "search",
            json!({"query": "screenshot", "includeSchema": true}),
        )
        .await;
    let schema_text = text(&with_schema);
    let marker = "\n// Schema: ";
    let start = schema_text.find(marker).expect("schema line") + marker.len();
    let schema: Value = serde_json::from_str(&schema_text[start..]).expect("schema JSON");
    let expected = match catalog::describe("screenshot") {
        Ok(catalog::Answer::Tool(tool)) => tool.schema.expect("schema"),
        _ => panic!("describe screenshot"),
    };
    assert_eq!(schema, expected);

    let windows = wire.call_tool("search", json!({"query": "window"})).await;
    let windows_text = text(&windows);
    assert!(windows_text.starts_with("type Window = "), "{windows_text}");
    assert_eq!(
        windows_text.matches("type Window = ").count(),
        1,
        "{windows_text}"
    );
    assert!(
        windows_text.matches("pasokon.").count() >= 2,
        "{windows_text}"
    );

    wire.close_stdin().await;
    let _ = wire.wait_exit(std::time::Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_category_and_unknown_argument_are_errors() {
    let env = Env::new();
    let mut wire = code(&env, None).await;
    let wrong = wire.call_tool("search", json!({"category": "nope"})).await;
    assert_eq!(wrong["result"]["isError"], json!(true));
    assert_eq!(
        text(&wrong),
        "{\"error\":{\"code\":\"invalid_input\",\"message\":\"There is no such category.\"}}"
    );

    let unknown = wire
        .call_tool("search", json!({"query": "click", "extra": "SECRET_EXTRA"}))
        .await;
    assert_eq!(unknown["result"]["isError"], json!(true));
    let unknown_text = text(&unknown);
    let body: Value = serde_json::from_str(&unknown_text).expect("error JSON");
    assert_eq!(body["error"]["code"], json!("invalid_input"));
    assert_eq!(body["error"]["message"], json!(ARGUMENTS_MESSAGE));
    assert!(!unknown_text.contains("SECRET_EXTRA"), "{unknown_text}");
    assert!(!unknown_text.contains("extra"), "{unknown_text}");

    wire.close_stdin().await;
    let _ = wire.wait_exit(std::time::Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_tool_is_found_by_camel_case_and_no_answer_uses_snake_case_names() {
    let env = Env::new();
    let mut wire = code(&env, None).await;
    let table = catalog::table();
    let snake_names: Vec<&str> = table
        .iter()
        .map(|info| info.name)
        .filter(|name| name.contains('_'))
        .collect();
    let mut answers = Vec::new();
    answers.push(text(&wire.call_tool("search", json!({})).await));
    for category in pasokon::catalog::Category::ALL {
        answers.push(text(
            &wire
                .call_tool("search", json!({"category": category.name()}))
                .await,
        ));
    }
    for info in &table {
        let camel = catalog::camel_case(info.name);
        let response = wire.call_tool("search", json!({"query": camel})).await;
        assert_eq!(response["result"]["isError"], json!(false), "{camel}");
        let answer = text(&response);
        let signature = format!("pasokon.{camel}(");
        assert!(
            answer.contains(&signature),
            "{camel} did not find {signature}: {answer}"
        );
        answers.push(answer);
    }
    for answer in &answers {
        for snake in &snake_names {
            assert!(!answer.contains(snake), "{snake} in answer: {answer}");
        }
    }
    wire.close_stdin().await;
    let _ = wire.wait_exit(std::time::Duration::from_secs(3)).await;
}
