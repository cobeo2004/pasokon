#[path = "../cli/map/browser_cases.rs"]
mod browser_cases;
#[path = "../cli/map/cases.rs"]
mod cases;

use pasokon::catalog::Answer;
use serde_json::Value;

fn schema_for(name: &str) -> Value {
    match pasokon::catalog::describe(name) {
        Ok(Answer::Tool(tool)) => tool.schema.expect("schema"),
        _ => panic!("describe({name}) did not return one tool"),
    }
}

#[test]
fn cli_cases_only_use_schema_properties_and_cover_required_ones() {
    let all = cases::cases("/tmp/workspace");
    assert_eq!(all.len(), 30, "CLI cases cover every tool");
    let table_names: Vec<&str> = pasokon::catalog::table()
        .iter()
        .map(|info| info.name)
        .collect();
    for case in &all {
        assert!(
            table_names.contains(&case.tool),
            "unknown tool {} from command {}",
            case.tool,
            case.command
        );
        assert!(case.args.iter().all(|arg| !arg.is_empty()));
        let schema = schema_for(case.tool);
        let properties = schema
            .get("properties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let args = case.expected.as_object().expect("CLI case args object");
        for key in args.keys() {
            assert!(
                properties.contains_key(key),
                "{} case passes unknown argument {key}",
                case.tool
            );
        }
        for name in required {
            assert!(
                args.contains_key(name),
                "{} case misses required argument {name}",
                case.tool
            );
        }
    }
}
