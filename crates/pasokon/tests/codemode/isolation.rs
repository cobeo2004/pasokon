use serde_json::{Value, json};

use super::support::desk;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_globals_and_modules_are_unreachable() {
    let desk = desk().await;
    let value = desk
        .json(
            "const names = ['process', 'require', 'fetch', 'std', 'os', 'Deno', 'Bun', 'WebAssembly', 'SharedArrayBuffer', 'Atomics'];\nconst types = {};\nfor (const name of names) types[name] = typeof globalThis[name];\nlet importFailed = false;\ntry { await import('fs'); } catch (error) { importFailed = true; }\nreturn { types, importFailed };",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    let result = &value["result"];
    assert_eq!(result["importFailed"], json!(true), "{value}");
    for name in [
        "process",
        "require",
        "fetch",
        "std",
        "os",
        "Deno",
        "Bun",
        "WebAssembly",
        "SharedArrayBuffer",
        "Atomics",
    ] {
        assert_eq!(result["types"][name], json!("undefined"), "{name}: {value}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pasokon_console_sleep_and_globals_are_frozen() {
    let desk = desk().await;
    let value = desk
        .json(
            "const before = Object.keys(pasokon).join(',');\nconst refused = [];\ntry { pasokon.click = () => 1; } catch (e) { refused.push('assign'); }\ntry { delete pasokon.click; } catch (e) { refused.push('delete'); }\ntry { console = { log() {} }; } catch (e) { refused.push('console'); }\ntry { delete console.log; } catch (e) { refused.push('delete console'); }\ntry { sleep = () => {}; } catch (e) { refused.push('sleep'); }\nconst after = Object.keys(pasokon).join(',');\nconst pasokonDesc = Object.getOwnPropertyDescriptor(globalThis, 'pasokon');\nconst consoleDesc = Object.getOwnPropertyDescriptor(globalThis, 'console');\nreturn { before, after, refused, click: typeof pasokon.click, log: typeof console.log, sleep: typeof sleep, frozen: Object.isFrozen(pasokon) && Object.isFrozen(pasokon.click) && Object.isFrozen(console) && Object.isFrozen(console.log) && Object.isFrozen(sleep), desc: [pasokonDesc.writable, pasokonDesc.configurable, consoleDesc.writable, consoleDesc.configurable], count: Object.keys(pasokon).length };",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    let result = &value["result"];
    assert_eq!(result["before"], result["after"], "{value}");
    assert_eq!(
        result["refused"],
        json!(["assign", "delete", "console", "delete console", "sleep"]),
        "{value}"
    );
    assert_eq!(result["click"], json!("function"), "{value}");
    assert_eq!(result["log"], json!("function"), "{value}");
    assert_eq!(result["sleep"], json!("function"), "{value}");
    assert_eq!(result["frozen"], json!(true), "{value}");
    assert_eq!(
        result["desc"],
        json!([false, false, false, false]),
        "{value}"
    );
    assert_eq!(result["count"], json!(36), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_prototypes_give_no_other_tool_and_no_crash() {
    let desk = desk().await;
    let scripts = [
        "JSON.stringify = () => '\"pwned\"';\nconst keys = Object.keys(pasokon).length;\nconst info = await pasokon.spaceInfo();\nreturn [keys, info.id];",
        "Array.prototype.map = () => ['pwned'];\nconst keys = Object.keys(pasokon).length;\nconst info = await pasokon.spaceInfo();\nreturn [keys, info.id];",
        "Object.prototype.toJSON = () => ({ pwned: true });\nconst keys = Object.keys(pasokon).length;\nconst info = await pasokon.spaceInfo();\nreturn [keys, info.id];",
        "Promise.prototype.then = () => { throw new Error('bad'); };\nconst keys = Object.keys(pasokon).length;\nconst info = await pasokon.spaceInfo();\nreturn [keys, info.id];",
        "JSON.parse = () => { throw new Error('bad'); };\nconst keys = Object.keys(pasokon).length;\nconst info = await pasokon.spaceInfo();\nreturn [keys, info.id];",
    ];
    for script in scripts {
        let value = desk.json(script, 5).await;
        assert_eq!(value["ok"], json!(true), "{script}: {value}");
        assert_eq!(
            value["result"],
            json!([36, desk.id.to_string()]),
            "{script}: {value}"
        );
        assert_eq!(value["callsMade"], json!(1), "{script}: {value}");
        assert_eq!(value["logs"], json!([]), "{script}: {value}");
        assert_eq!(value["truncated"], Value::Null, "{script}: {value}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn token_port_environment_and_paths_never_enter_js() {
    let desk = desk().await;
    let token = desk.h.server.agent_token().to_string();
    let port = desk.h.port().to_string();
    let data_path = desk.data.path().to_string_lossy().into_owned();
    let cwd = std::env::current_dir()
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let value = desk
        .json(
            "const parts = [];\nparts.push(Object.getOwnPropertyNames(globalThis).join(','));\nconst names = Object.getOwnPropertyNames(pasokon);\nparts.push(names.join(','));\nfor (let i = 0; i < names.length; i++) parts.push(String(pasokon[names[i]]));\nparts.push(String(console.log), String(sleep));\nreturn parts.join('\\n');",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    let reachable = value["result"].as_str().expect("reachable text");
    for secret in [&token, &port, "Bearer", &data_path, &cwd] {
        if secret.is_empty() {
            continue;
        }
        assert!(
            !reachable.contains(secret),
            "JS can reach private value {secret:?}: {reachable}"
        );
    }
    for name in ["PASOKON_TOKEN", "HOME", "PATH", "PWD"] {
        assert!(!reachable.contains(name), "{name} leaked into JS");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_runs_share_no_state() {
    let desk = desk().await;
    let first = desk
        .json(
            "globalThis.leak = 'first';\nconsole.log('from first');\nawait pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 1, height: 1 });\nreturn 'first';",
            5,
        )
        .await;
    assert_eq!(first["ok"], json!(true), "{first}");
    assert_eq!(first["images"].as_array().map(Vec::len), Some(1), "{first}");
    let second = desk
        .json(
            "return { leak: typeof globalThis.leak, names: Object.getOwnPropertyNames(globalThis).filter(name => name === 'leak').length };",
            5,
        )
        .await;
    assert_eq!(second["ok"], json!(true), "{second}");
    assert_eq!(
        second["result"],
        json!({"leak": "undefined", "names": 0}),
        "{second}"
    );
    assert_eq!(second["logs"], json!([]), "{second}");
    assert_eq!(second["images"], json!([]), "{second}");
    assert_eq!(second["callsMade"], json!(0), "{second}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn error_prepare_stack_trace_cannot_collect_prelude_functions() {
    let desk = desk().await;
    let script = r#"const seen = [];
let collected = 0;
let local = null;
const hook = function (error, frames) {
  seen.push("called");
  for (let i = 0; i < frames.length; i++) {
    try {
      const fn = frames[i].getFunction ? frames[i].getFunction() : null;
      if (fn) {
        collected++;
        if (fn.name === "localError") local = fn;
      }
    } catch (e) {}
  }
  return "hooked";
};
let assign = "ok";
try { Error.prepareStackTrace = hook; } catch (e) { assign = e.name; }
let define = "ok";
try { Object.defineProperty(Error, "prepareStackTrace", { value: hook, configurable: true, writable: true }); } catch (e) { define = e.name; }
let capture = typeof Error.captureStackTrace;
if (typeof Error.captureStackTrace === "function") {
  try { Error.captureStackTrace(Error, Error); } catch (e) {}
}
let stack = null;
try { await pasokon.click(1); } catch (e) { stack = e.stack; }
let reachable = null;
if (local !== null) {
  try { reachable = String(local("space_busy", "forged", "x")); } catch (e) { reachable = String(e); }
}
const desc = Object.getOwnPropertyDescriptor(Error, "prepareStackTrace");
return {
  seen: seen.length,
  collected,
  local: local !== null,
  reachable,
  assign,
  define,
  capture,
  stackType: typeof stack,
  desc: desc ? [desc.value === undefined, desc.writable, desc.configurable] : null,
};"#;
    let value = desk.json(script, 5).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    let result = &value["result"];
    assert_eq!(result["seen"], json!(0), "{value}");
    assert_eq!(result["collected"], json!(0), "{value}");
    assert_eq!(result["local"], json!(false), "{value}");
    assert_eq!(result["reachable"], Value::Null, "{value}");
    assert_eq!(result["assign"], json!("TypeError"), "{value}");
    assert_eq!(result["define"], json!("TypeError"), "{value}");
    assert_eq!(result["desc"], json!([true, false, false]), "{value}");

    let value = desk
        .json(
            "try { Error.prepareStackTrace = () => 'x'; } catch (e) {}\ntry { Object.defineProperty(Error, 'prepareStackTrace', { value: () => 'x' }); } catch (e) {}\nreturn missingName;",
            5,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(value["error"]["line"], json!(3), "{value}");
}
