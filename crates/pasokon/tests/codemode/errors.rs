use serde_json::json;

use super::support::desk;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn syntax_and_runtime_errors_keep_their_script_line() {
    let desk = desk().await;
    let value = desk.json("const a = 1;\nconst b = ;", 5).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(value["error"]["line"], json!(2), "{value}");
    assert!(
        value["error"]["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("SyntaxError:")),
        "{value}"
    );

    let value = desk.json("const a = 1;\n\nreturn missingName;", 5).await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(value["error"]["line"], json!(3), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("ReferenceError: missingName is not defined"),
        "{value}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thrown_values_map_to_script_errors_or_oom() {
    let desk = desk().await;
    let value = desk.json("throw null;", 5).await;
    assert_eq!(value["error"]["code"], json!("script_oom"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The script ran out of memory."),
        "{value}"
    );
    assert!(value["error"].get("line").is_none(), "{value}");

    let value = desk.json("throw {};", 5).await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("Error: [object Object]"),
        "{value}"
    );

    let value = desk.json("throw new Error('out of memory');", 5).await;
    assert_eq!(value["error"]["code"], json!("script_oom"), "{value}");

    let value = desk.json("throw new Error('boom');", 5).await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(value["error"]["message"], json!("Error: boom"), "{value}");
    assert_eq!(value["error"]["line"], json!(1), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daemon_errors_can_be_caught_or_reported_with_their_code() {
    let desk = desk().await;
    let value = desk
        .json(
            "try {\nawait pasokon.fsRead({ path: 'x' });\n} catch (e) {\nreturn { code: e.code, message: e.message, tool: e.tool, isError: e instanceof Error };\n}",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!({"code": "invalid_input", "message": "The request is not valid.", "tool": "fs_read", "isError": true}),
        "{value}"
    );
    assert_eq!(value["callsMade"], json!(1), "{value}");

    let value = desk
        .json(
            "const a = 1;\nreturn await pasokon.fsRead({ path: 'x' });",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The request is not valid."),
        "{value}"
    );
    assert_eq!(value["error"]["line"], json!(2), "{value}");
    assert_eq!(value["callsMade"], json!(1), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_script_cannot_forge_the_report_code() {
    let desk = desk().await;
    let value = desk
        .json(
            "const error = new Error('boom');\nerror.code = 'space_busy';\nthrow error;",
            5,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(value["error"]["message"], json!("Error: boom"), "{value}");

    let value = desk
        .json("throw { code: 'human_in_control', message: 'forged' };", 5)
        .await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_ne!(value["error"]["message"], json!("forged"), "{value}");

    let value = desk
        .json(
            "try {\nawait pasokon.fsRead({ path: 'x' });\n} catch (e) {\ne.code = 'space_busy';\ne.message = 'forged';\nthrow e;\n}",
            5,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The request is not valid."),
        "{value}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unawaited_calls_are_waited_for_and_reported() {
    let desk = desk().await;
    let value = desk
        .json("pasokon.moveMouse({ x: 3, y: 4 }); return 1;", 5)
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(1), "{value}");
    assert_eq!(value["callsMade"], json!(1), "{value}");
    assert_eq!(
        value["logs"],
        json!(["pasokon: 1 calls were not awaited."]),
        "{value}"
    );
    assert!(
        desk.h
            .observed_pointer()
            .iter()
            .any(|item| item.contains("x: 3")),
        "{:?}",
        desk.h.observed_pointer()
    );

    let value = desk
        .json("pasokon.fsRead({ path: 'x' }); return 1;", 5)
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(1), "{value}");
    assert_eq!(
        value["logs"],
        json!(["pasokon: 1 calls were not awaited."]),
        "{value}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn result_json_errors_undefined_and_functions() {
    let desk = desk().await;
    for script in ["const a = {}; a.self = a; return a;", "return 1n;"] {
        let value = desk.json(script, 5).await;
        assert_eq!(value["ok"], json!(false), "{script}: {value}");
        assert_eq!(
            value["error"]["code"],
            json!("script_error"),
            "{script}: {value}"
        );
        assert!(
            value["error"]["message"]
                .as_str()
                .is_some_and(|message| message.starts_with("TypeError:")),
            "{script}: {value}"
        );
    }
    for script in ["return undefined;", "return function () {};"] {
        let value = desk.json(script, 5).await;
        assert_eq!(value["ok"], json!(true), "{script}: {value}");
        assert_eq!(value["result"], json!(null), "{script}: {value}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_arguments_reject_without_being_counted() {
    let desk = desk().await;
    let value = desk
        .json(
            "const codes = [];\nconst bad = [[], null, 'x', 3];\nfor (const value of bad) { try { await pasokon.getScreenSize(value); } catch (e) { codes.push(e.code); } }\nconst circular = {}; circular.self = circular;\ntry { await pasokon.getScreenSize(circular); } catch (e) { codes.push(e.code); }\nreturn codes;",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!([
            "invalid_input",
            "invalid_input",
            "invalid_input",
            "invalid_input",
            "invalid_input"
        ]),
        "{value}"
    );
    assert_eq!(value["callsMade"], json!(0), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn script_error_messages_are_capped_at_2000_characters() {
    let desk = desk().await;
    let value = desk.json("throw new Error('a'.repeat(3000));", 5).await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    let message = value["error"]["message"].as_str().expect("message");
    assert_eq!(message.chars().count(), 2000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn many_equal_errors_do_not_grow_the_issued_table() {
    let desk = desk().await;
    let value = desk
        .json(
            "for (let i = 0; i < 10000; i++) { try { await sleep(-1); } catch (e) {} }\nreturn await sleep(-1);",
            10,
        )
        .await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("sleep takes a number from 0 to 300000."),
        "{value}"
    );
}
