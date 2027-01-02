//! PD-DESIGN-FILE-LOSS-01 — a `.sgendesign` keeps the properties of every component kind.
//! The kinds and their properties come from the editor itself, so a new one is covered too.
use eluslot_host::uidesign_doc::{
    build_preview_html, parse_design_json, serialize_design, DesignDoc,
};
use serde_json::{json, Map, Value};

const EDITOR: &str = include_str!("../../../ui/app.js");

/// `["Slider", ["value", "min"]],` in the editor's table of kinds.
fn kinds() -> Vec<(String, Vec<String>)> {
    let table = EDITOR
        .split_once("const UI_BHV_SECTIONS = [")
        .and_then(|(_, rest)| rest.split_once("const UI_BHV_PROPS"))
        .expect("the table of kinds")
        .0;
    let found: Vec<_> = table
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("[\""))
        .map(|line| serde_json::from_str(line.trim_end_matches(',')).expect("one kind a line"))
        .collect();
    assert!(found.len() > 60, "only {} kinds", found.len());
    found
}

fn values() -> Vec<Value> {
    vec![
        json!(""),
        json!("5"),
        json!("true"),
        json!("null"),
        json!(" a\r\n\tb "),
        json!("</script><b>&\"']]>"),
        json!("中文😀\u{1}\u{ffff}"),
        json!(0),
        json!(-3.5),
        json!(9_007_199_254_740_991_u64),
        json!(-9_007_199_254_740_991_i64),
        json!(true),
        json!(null),
        json!(["a", "</script>", 1, { "k": [null, false] }]),
    ]
}

/// One component of each kind; the properties get the special values in turn.
fn design(shift: usize) -> Value {
    let values = values();
    let mut nodes = vec![json!({
        "id": "form", "type": "Form", "parentId": null, "props": {}, "bddHint": "", "tddHint": "",
        "behaviorHints": [], "scope": "ui", "uiExclusive": true
    })];
    for (at, (kind, names)) in kinds().iter().enumerate() {
        let mut properties = Map::new();
        for (i, name) in names.iter().enumerate() {
            properties.insert(name.clone(), values[(at + i + shift) % values.len()].clone());
        }
        nodes.push(json!({
            "id": format!("n{at}"), "type": kind, "parentId": "form",
            "props": {"name": kind, "x": 1, "y": 2.5, "w": 8, "h": 9}, "properties": properties,
            "bddHint": "g", "tddHint": "t", "behaviorHints": ["click"],
            "scope": "ui", "uiExclusive": true
        }));
    }
    json!({
        "format": "sgenaxis.design", "formatVersion": 1,
        "meta": {"title": "T", "updatedAt": "", "targetStack": "s", "gridSize": 0,
                 "formSize": "800x600", "guides": {"v": [1, 2.5], "h": []}},
        "nodes": nodes, "selection": "n1", "product_pass": false
    })
}

fn refused(doc: &Value) -> String {
    parse_design_json(&doc.to_string()).unwrap_err().to_string()
}

#[test]
fn every_property_of_every_kind_survives_load_save_load() {
    for shift in 0..values().len() {
        let original = design(shift);
        let doc = parse_design_json(&original.to_string()).expect("load");
        let saved = serialize_design(&doc).expect("save");
        assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(), original);
        assert_eq!(parse_design_json(&saved).unwrap(), doc);
    }
}

#[test]
fn a_file_of_an_earlier_version_opens_and_gets_no_new_field() {
    let mut old = design(0);
    for node in old["nodes"].as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("properties");
    }
    let doc = parse_design_json(&old.to_string()).unwrap();
    let saved: Value = serde_json::from_str(&serialize_design(&doc).unwrap()).unwrap();
    assert_eq!(saved, old);
    old["nodes"][1]["properties"] = json!({});
    let doc = parse_design_json(&old.to_string()).unwrap();
    let saved: Value = serde_json::from_str(&serialize_design(&doc).unwrap()).unwrap();
    assert_eq!(saved, old, "an empty set of properties stays as it is");
}

#[test]
fn properties_of_another_type_are_refused_with_their_place() {
    for bad in [json!(null), json!([]), json!("x"), json!(1), json!(true)] {
        let mut doc = design(0);
        doc["nodes"][1]["properties"] = bad;
        let error = refused(&doc);
        assert!(error.ends_with("DESIGN_CODEC_INVALID_FIELD:/nodes/1/properties"), "{error}");
    }
}

#[test]
fn properties_keep_to_the_limits_of_the_file() {
    let max = 1_048_576;
    for (len, fits) in [(max - 1, true), (max, true), (max + 1, false)] {
        let mut doc = design(0);
        doc["nodes"][1]["properties"]["text"] = json!("a".repeat(len));
        assert_eq!(parse_design_json(&doc.to_string()).is_ok(), fits, "{len}");
        // The same when it comes from memory.
        let typed: DesignDoc = serde_json::from_value(doc).unwrap();
        assert_eq!(serialize_design(&typed).is_ok(), fits, "{len}");
    }
    for (depth, fits) in [(20, true), (200, false)] {
        let mut doc = design(0);
        doc["nodes"][1]["properties"]["deep"] = (0..depth).fold(json!(1), |v, _| json!([v]));
        assert_eq!(parse_design_json(&doc.to_string()).is_ok(), fits, "{depth}");
    }
    let text = design(0).to_string().replacen("\"properties\":{", "\"properties\":{\"big\":9007199254740992,", 1);
    let error = parse_design_json(&text).unwrap_err().to_string();
    assert!(error.contains("DESIGN_NUMBER_UNREPRESENTABLE:/nodes/1/properties/big"), "{error}");
}

#[test]
fn a_preview_has_nothing_of_the_properties() {
    let mut doc = design(0);
    doc["nodes"][1]["properties"]["text"] = json!("</script><script>marker()</script>");
    let doc = parse_design_json(&doc.to_string()).unwrap();
    let html = build_preview_html(&doc).unwrap();
    assert!(!html.contains("marker"));
    assert_eq!(html.matches("<script").count(), 1);
}
