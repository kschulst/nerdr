use crate::methods::{describe, describe_notifications, PROTOCOL_VERSION};
use schemars::generate::SchemaSettings;
use serde_json::{json, Value};

fn openrpc() -> Value {
    let settings = SchemaSettings::draft2020_12().with(|s| {
        s.meta_schema = None;
        s.definitions_path = "/components/schemas".into();
    });
    let mut generator = settings.into_generator();
    let described = describe(&mut generator);
    let notifications = describe_notifications(&mut generator);
    let definitions = generator.take_definitions(true);

    let methods: Vec<Value> = described
        .into_iter()
        .map(|m| {
            let params_schema = match m["params"]["$ref"].as_str() {
                Some(r) => &definitions[r.rsplit('/').next().unwrap()],
                None => &m["params"],
            };
            let required = &params_schema["required"];
            let params: Vec<Value> = params_schema["properties"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, schema)| {
                    let required = required
                        .as_array()
                        .is_some_and(|r| r.contains(&json!(name)));
                    json!({"name": name, "required": required, "schema": schema})
                })
                .collect();
            json!({
                "name": m["name"],
                "description": m["description"],
                "paramStructure": "by-name",
                "params": params,
                "result": {"name": "result", "schema": m["result"]},
            })
        })
        .collect();

    json!({
        "openrpc": "1.3.2",
        "info": {"title": "nerdr-core", "version": PROTOCOL_VERSION.to_string()},
        "methods": methods,
        "x-notifications": notifications,
        "components": {"schemas": definitions},
    })
}

#[test]
fn schema_is_up_to_date() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/openrpc.json");
    let fresh = serde_json::to_string_pretty(&openrpc()).unwrap() + "\n";
    if std::env::var_os("NERDR_CORE_UPDATE_SCHEMA").is_some() {
        std::fs::write(&path, &fresh).unwrap();
    }
    let checked_in = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        checked_in == fresh,
        "schema/openrpc.json is out of date; regenerate it with:\n  NERDR_CORE_UPDATE_SCHEMA=1 cargo test -p nerdr-core-protocol"
    );
}
