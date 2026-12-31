//! Cleaning the JSON schemas that schemars writes.

use serde_json::{Map, Value};

/// Converts a schemars schema to a cleaned JSON value for output and signatures.
pub(crate) fn clean(schema: &schemars::Schema) -> Value {
    let mut value = schema.as_value().clone();
    clean_node(&mut value);
    value
}

fn clean_node(value: &mut Value) {
    let Some(map) = value.as_object_mut() else {
        return;
    };
    map.remove("$schema");
    map.remove("title");
    map.remove("format");
    if map.get("default").is_some_and(Value::is_null) {
        map.remove("default");
    }
    unwrap_nullable_type(map);
    if let Some(Value::Array(values)) = map.get_mut("enum") {
        values.retain(|value| !value.is_null());
    }
    if let Some(Value::Object(children)) = map.get_mut("properties") {
        for child in children.values_mut() {
            clean_node(child);
        }
    }
    if let Some(items) = map.get_mut("items") {
        clean_node(items);
    }
    if let Some(Value::Object(defs)) = map.get_mut("$defs") {
        for child in defs.values_mut() {
            clean_node(child);
        }
    }
}

fn unwrap_nullable_type(map: &mut Map<String, Value>) {
    let Some(Value::Array(types)) = map.get("type") else {
        return;
    };
    if types.len() != 2 || !types.iter().any(|value| value == "null") {
        return;
    }
    let other = types.iter().find(|value| *value != "null").cloned();
    if let Some(other) = other {
        map.insert("type".to_string(), other);
    }
}
