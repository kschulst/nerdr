//! The API only grows. `schema/released.openrpc.json` is the API as last
//! released; the current schema must accept everything that one accepted and
//! give every answer field that one gave.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Node {
    required: bool,
    kinds: BTreeSet<String>,
    values: BTreeSet<String>,
}

type Nodes = BTreeMap<String, Node>;

fn visit(doc: &Value, s: &Value, path: &str, out: &mut Nodes, depth: u8) {
    if depth > 16 {
        return;
    }
    if let Some(name) = s["$ref"]
        .as_str()
        .and_then(|r| r.strip_prefix("#/components/schemas/"))
    {
        return visit(
            doc,
            &doc["components"]["schemas"][name],
            path,
            out,
            depth + 1,
        );
    }
    let kinds: Vec<&str> = match &s["type"] {
        Value::String(t) => vec![t],
        Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    let node = out.entry(path.to_string()).or_default();
    node.kinds.extend(kinds.iter().map(|k| k.to_string()));
    let constants = s["enum"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(s.get("const"));
    node.values.extend(constants.map(Value::to_string));
    for member in ["anyOf", "oneOf", "allOf"]
        .iter()
        .flat_map(|k| s[*k].as_array())
        .flatten()
    {
        visit(doc, member, path, out, depth + 1);
    }
    let required: Vec<&str> = s["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for (name, schema) in s["properties"].as_object().into_iter().flatten() {
        let child = format!("{path}.{name}");
        visit(doc, schema, &child, out, depth + 1);
        out.get_mut(&child).unwrap().required = required.contains(&name.as_str());
    }
    if s.get("items").is_some() {
        visit(doc, &s["items"], &format!("{path}[]"), out, depth + 1);
    }
}

/// Everything clients send and everything they get back, by path.
fn flatten(doc: &Value) -> (Nodes, Nodes) {
    let (mut inputs, mut outputs) = (Nodes::new(), Nodes::new());
    for m in doc["methods"].as_array().into_iter().flatten() {
        let name = m["name"].as_str().unwrap_or_default();
        for p in m["params"].as_array().into_iter().flatten() {
            let path = format!("{name}({})", p["name"].as_str().unwrap_or_default());
            visit(doc, &p["schema"], &path, &mut inputs, 0);
            inputs.get_mut(&path).unwrap().required = p["required"] == true;
        }
        visit(
            doc,
            &m["result"]["schema"],
            &format!("{name} ->"),
            &mut outputs,
            0,
        );
    }
    for n in doc["x-notifications"].as_array().into_iter().flatten() {
        let name = n["name"].as_str().unwrap_or_default();
        visit(doc, &n["params"], &format!("{name} ->"), &mut outputs, 0);
    }
    (inputs, outputs)
}

fn breaks(old: &Value, new: &Value) -> Vec<String> {
    let ((old_in, old_out), (new_in, new_out)) = (flatten(old), flatten(new));
    let mut out = Vec::new();
    for (path, o) in &old_in {
        let Some(n) = new_in.get(path) else {
            out.push(format!("{path}: removed"));
            continue;
        };
        if !n.kinds.is_empty() && !o.kinds.is_subset(&n.kinds) {
            out.push(format!("{path}: accepts fewer types"));
        }
        if !n.values.is_empty() && !o.values.is_subset(&n.values) {
            out.push(format!("{path}: accepts fewer values"));
        }
        if n.required && !o.required {
            out.push(format!("{path}: newly required"));
        }
    }
    let old_methods: BTreeSet<&str> = old_out
        .keys()
        .filter_map(|p| p.strip_suffix(" ->"))
        .collect();
    for (path, n) in new_in.iter().filter(|(p, _)| !old_in.contains_key(*p)) {
        if n.required && old_methods.contains(path.split('(').next().unwrap()) {
            out.push(format!("{path}: new and required"));
        }
    }
    for (path, o) in &old_out {
        let Some(n) = new_out.get(path) else {
            out.push(format!("{path}: removed"));
            continue;
        };
        if (!o.kinds.is_empty() && n.kinds.is_empty())
            || !(o.kinds.is_empty() || n.kinds.is_subset(&o.kinds))
        {
            out.push(format!("{path}: types changed or lost"));
        }
        if !o.values.is_empty() && (n.values.is_empty() || !n.values.is_subset(&o.values)) {
            out.push(format!("{path}: values changed or lost"));
        }
        if o.required && !n.required {
            out.push(format!("{path}: may be missing now"));
        }
    }
    out
}

fn schema_file(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_api_only_grows_since_the_last_release() {
    let broken = breaks(
        &schema_file("released.openrpc.json"),
        &schema_file("openrpc.json"),
    );
    assert!(
        broken.is_empty(),
        "these changes break clients of the released API:\n{}",
        broken.join("\n")
    );
}

fn doc(params: Value, result: Value) -> Value {
    json!({"methods": [{"name": "m", "params": params, "result": {"schema": result}}], "components": {"schemas": {}}})
}

fn object(props: Value, required: Value) -> Value {
    json!({"type": "object", "properties": props, "required": required})
}

#[test]
fn growing_is_allowed() {
    let base = doc(
        json!([{"name": "t", "required": true, "schema": {"type": "string"}},
               {"name": "o", "required": false, "schema": {"type": "string", "enum": ["a", "b"]}}]),
        object(
            json!({"x": {"type": "string"}, "y": {"type": ["integer", "null"]}}),
            json!(["x"]),
        ),
    );
    let grown = doc(
        json!([{"name": "t", "required": true, "schema": {"type": "string"}},
               {"name": "o", "required": false, "schema": {"type": "string", "enum": ["a", "b", "c"]}},
               {"name": "n", "required": false, "schema": {"type": "string"}}]),
        object(
            json!({"x": {"type": "string"}, "y": {"type": "integer"}, "z": {"type": "string"}}),
            json!(["x"]),
        ),
    );
    assert_eq!(breaks(&base, &base), Vec::<String>::new());
    assert_eq!(breaks(&base, &grown), Vec::<String>::new());
}

#[test]
fn breaking_is_caught() {
    let base = doc(
        json!([{"name": "t", "required": true, "schema": {"type": "string"}},
               {"name": "o", "required": false, "schema": {"type": "string", "enum": ["a", "b"]}}]),
        object(
            json!({"x": {"type": "string", "enum": ["p"]}, "y": {"type": ["integer", "null"]}}),
            json!(["x"]),
        ),
    );
    let broken = doc(
        json!([{"name": "t", "required": true, "schema": {"type": "integer"}},
               {"name": "o", "required": true, "schema": {"type": "string", "enum": ["a"]}},
               {"name": "n", "required": true, "schema": {"type": "string"}}]),
        object(
            json!({"x": true, "y": {"type": ["integer", "string", "null"]}}),
            json!([]),
        ),
    );
    let found = breaks(&base, &broken).join("\n");
    for expected in [
        "m(t): accepts fewer types",
        "m(o): newly required",
        "m(o): accepts fewer values",
        "m(n): new and required",
        "m ->.x: types changed or lost",
        "m ->.x: values changed or lost",
        "m ->.x: may be missing now",
        "m ->.y: types changed or lost",
    ] {
        assert!(found.contains(expected), "missed {expected:?} in:\n{found}");
    }
    let gone = json!({"methods": [], "components": {"schemas": {}}});
    assert!(breaks(&base, &gone).contains(&"m ->: removed".to_string()));
    assert!(breaks(&base, &gone).contains(&"m(t): removed".to_string()));
}

#[test]
fn a_notification_is_checked_like_an_answer() {
    let with = |props: Value| {
        json!({"methods": [], "components": {"schemas": {}},
               "x-notifications": [{"name": "n", "params": object(props, json!(["x"]))}]})
    };
    let base = with(json!({"x": {"type": "string"}, "y": {"type": "string"}}));
    let grown =
        with(json!({"x": {"type": "string"}, "y": {"type": "string"}, "z": {"type": "string"}}));
    let shrunk = with(json!({"x": {"type": "string"}}));
    assert_eq!(breaks(&base, &grown), Vec::<String>::new());
    assert_eq!(breaks(&base, &shrunk), vec!["n ->.y: removed".to_string()]);
}
