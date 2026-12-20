//! M03 C1 — `.sgendesign` codec field preservation (PD-UIALIGN-DESIGNER-PERSIST-01).
//! Cases follow the Owner-adopted packet (module-spec.json rev 9c164ed1…): 24 plan cases
//! (c1_01..c1_24) plus correction recipes R01..R12. Public codec API only.
use eluslot_host::uidesign_doc::{parse_design_json, serialize_design, DesignDoc, DesignGuides};
use eluslot_host::HostError;
use serde_json::{json, Number, Value};

const MAX_BYTES: usize = 16_777_216;
const MAX_STRING: usize = 1_048_576;

fn baseline() -> Value {
    json!({
        "format": "sgenaxis.design",
        "formatVersion": 1,
        "meta": {"title": "Sample Transport Form", "updatedAt": "2026-10-24T00:00:00Z", "targetStack": "vanilla-tauri"},
        "nodes": [
            {"id": "node-form-root", "type": "Form", "parentId": null,
             "props": {"name": "Form", "x": 0, "y": 0, "w": 800, "h": 600, "zIndex": 0, "layout": "none"},
             "bddHint": "Given 設計表單已開啟", "tddHint": "round-trip .sgendesign; product_pass never true",
             "behaviorHints": []},
            {"id": "node-btn-play", "type": "Button", "parentId": "node-form-root",
             "props": {"name": "Play", "x": 24, "y": 40, "w": 96, "h": 32, "zIndex": 1},
             "bddHint": "Given Play 按鈕可見", "tddHint": "", "behaviorHints": ["hover", "click"]}
        ],
        "selection": "node-btn-play",
        "product_pass": false
    })
}

fn ui_fields() -> Value {
    let mut v = baseline();
    v["meta"]["gridSize"] = json!(8);
    v["meta"]["formSize"] = json!("800x600");
    v["meta"]["guides"] = json!({"v": [12, 144], "h": [24, 72]});
    for n in v["nodes"].as_array_mut().unwrap() {
        n["scope"] = json!("ui");
        n["uiExclusive"] = json!(true);
    }
    v
}

fn text(v: &Value) -> String {
    serde_json::to_string(v).unwrap()
}

fn err_text(r: Result<DesignDoc, HostError>) -> String {
    match r {
        Err(HostError::Settings(m)) => m,
        Err(other) => panic!("unexpected error variant: {other}"),
        Ok(_) => panic!("expected rejection, got Ok"),
    }
}

fn parse_err(raw: &str) -> String {
    err_text(parse_design_json(raw))
}

/// parse → serialize → reparse; returns first parse and serialized JSON value.
fn roundtrip(raw: &str) -> (DesignDoc, Value) {
    let doc = parse_design_json(raw).expect("parse");
    let out = serialize_design(&doc).expect("serialize");
    let again = parse_design_json(&out).expect("reparse");
    assert_eq!(doc, again, "reparse differs");
    (doc, serde_json::from_str(&out).unwrap())
}

fn with_node0_props(extra: Value) -> String {
    let mut v = ui_fields();
    for (k, val) in extra.as_object().unwrap() {
        v["nodes"][0]["props"][k] = val.clone();
    }
    text(&v)
}

fn with_node1_custom(token: &str) -> String {
    let t = text(&ui_fields());
    t.replacen(
        "\"name\":\"Play\"",
        &format!("\"name\":\"Play\",\"customNumber\":{token}"),
        1,
    )
}

#[test]
fn c1_01_baseline_roundtrip_adds_no_new_keys() {
    let (_, out) = roundtrip(&text(&baseline()));
    assert_eq!(out, baseline());
}

#[test]
fn c1_02_nested_props_and_array_order_retained() {
    let raw = with_node0_props(json!({"tree": {"z": [3, 1, 2, {"k": [true, null, "s"]}], "a": {"b": [[1], [2, 3]]}}}));
    let (doc, out) = roundtrip(&raw);
    assert_eq!(out, serde_json::from_str::<Value>(&raw).unwrap());
    assert_eq!(doc.nodes[0].props["tree"]["z"], json!([3, 1, 2, {"k": [true, null, "s"]}]));
}

#[test]
fn c1_03_all_five_ui_fields_preserved() {
    let (doc, out) = roundtrip(&text(&ui_fields()));
    assert_eq!(doc.meta.grid_size, Some(Number::from(8)));
    assert_eq!(doc.meta.form_size.as_deref(), Some("800x600"));
    assert_eq!(
        doc.meta.guides,
        Some(DesignGuides { v: vec![12.into(), 144.into()], h: vec![24.into(), 72.into()] })
    );
    for n in &doc.nodes {
        assert_eq!(n.scope.as_deref(), Some("ui"));
        assert_eq!(n.ui_exclusive, Some(true));
    }
    assert_eq!(out, ui_fields());
}

#[test]
fn c1_04_grid_zero_retained() {
    let mut v = ui_fields();
    v["meta"]["gridSize"] = json!(0);
    let (doc, out) = roundtrip(&text(&v));
    assert_eq!(doc.meta.grid_size, Some(Number::from(0)));
    assert_eq!(out["meta"]["gridSize"], json!(0));
}

#[test]
fn c1_05_ui_exclusive_false_retained() {
    let mut v = ui_fields();
    v["nodes"][1]["uiExclusive"] = json!(false);
    let (doc, out) = roundtrip(&text(&v));
    assert_eq!(doc.nodes[1].ui_exclusive, Some(false));
    assert_eq!(out["nodes"][1]["uiExclusive"], json!(false));
    assert_eq!(doc.nodes[0].ui_exclusive, Some(true));
}

#[test]
fn c1_06_empty_guides_retained() {
    let mut v = ui_fields();
    v["meta"]["guides"] = json!({"v": [], "h": []});
    let (doc, out) = roundtrip(&text(&v));
    assert_eq!(doc.meta.guides, Some(DesignGuides { v: vec![], h: vec![] }));
    assert_eq!(out["meta"]["guides"], json!({"v": [], "h": []}));
}

#[test]
fn c1_06b_guides_keep_order_and_duplicates() {
    let mut v = ui_fields();
    v["meta"]["guides"] = json!({"v": [72, 12, 72, 12.5], "h": [0, 0]});
    let (doc, out) = roundtrip(&text(&v));
    assert_eq!(doc.meta.guides.as_ref().unwrap().v.len(), 4);
    assert_eq!(out["meta"]["guides"], json!({"v": [72, 12, 72, 12.5], "h": [0, 0]}));
}

#[test]
fn c1_07_absent_fields_stay_absent() {
    let (doc, out) = roundtrip(&text(&baseline()));
    assert!(doc.meta.grid_size.is_none() && doc.meta.form_size.is_none() && doc.meta.guides.is_none());
    assert!(doc.nodes.iter().all(|n| n.scope.is_none() && n.ui_exclusive.is_none()));
    for k in ["gridSize", "formSize", "guides"] {
        assert!(out["meta"].get(k).is_none(), "{k} synthesized");
    }
    for n in out["nodes"].as_array().unwrap() {
        assert!(n.get("scope").is_none() && n.get("uiExclusive").is_none());
    }
}

fn assert_prefix(raw: String, prefix: &str) {
    let m = parse_err(&raw);
    assert!(m.starts_with(prefix), "want prefix {prefix:?}, got {m:?}");
}

#[test]
fn c1_08_grid_wrong_type() {
    let mut v = ui_fields();
    v["meta"]["gridSize"] = json!("8");
    assert_prefix(text(&v), "DESIGN_CODEC_INVALID_FIELD:/meta/gridSize");
}

#[test]
fn c1_09_guides_null_invalid() {
    let mut v = ui_fields();
    v["meta"]["guides"] = Value::Null;
    assert_prefix(text(&v), "DESIGN_CODEC_INVALID_FIELD:/meta/guides");
}

#[test]
fn c1_10_ui_exclusive_wrong_type() {
    let mut v = ui_fields();
    v["nodes"][1]["uiExclusive"] = json!("false");
    assert_prefix(text(&v), "DESIGN_CODEC_INVALID_FIELD:/nodes/1/uiExclusive");
}

#[test]
fn c1_11_scope_wrong_type() {
    let mut v = ui_fields();
    v["nodes"][1]["scope"] = json!(42);
    assert_prefix(text(&v), "DESIGN_CODEC_INVALID_FIELD:/nodes/1/scope");
}

#[test]
fn c1_11b_null_and_partial_new_fields_invalid() {
    type Mutation = fn(&mut Value);
    let cases: [(&str, Mutation); 5] = [
        ("/meta/formSize", |v| v["meta"]["formSize"] = Value::Null),
        ("/nodes/0/scope", |v| v["nodes"][0]["scope"] = Value::Null),
        ("/nodes/0/uiExclusive", |v| v["nodes"][0]["uiExclusive"] = Value::Null),
        ("/meta/guides", |v| v["meta"]["guides"] = json!({"v": []})),
        ("/meta/guides", |v| v["meta"]["guides"] = json!({"h": []})),
    ];
    for (ptr, set) in cases {
        let mut v = ui_fields();
        set(&mut v);
        assert_prefix(text(&v), &format!("DESIGN_CODEC_INVALID_FIELD:{ptr}"));
    }
}

#[test]
fn c1_12_unknown_root() {
    let mut v = ui_fields();
    v["futureRoot"] = json!({"keep": "or reject"});
    assert_prefix(text(&v), "DESIGN_CODEC_UNKNOWN_FIELD:/futureRoot");
}

#[test]
fn c1_13_unknown_meta() {
    let mut v = ui_fields();
    v["meta"]["futureMeta"] = json!({"keep": "or reject"});
    assert_prefix(text(&v), "DESIGN_CODEC_UNKNOWN_FIELD:/meta/futureMeta");
}

#[test]
fn c1_14_unknown_node() {
    let mut v = ui_fields();
    v["nodes"][1]["futureNode"] = json!({"keep": "or reject"});
    assert_prefix(text(&v), "DESIGN_CODEC_UNKNOWN_FIELD:/nodes/1/futureNode");
}

#[test]
fn c1_15_unknown_guides() {
    let mut v = ui_fields();
    v["meta"]["guides"]["future"] = json!({"keep": "or reject"});
    assert_prefix(text(&v), "DESIGN_CODEC_UNKNOWN_FIELD:/meta/guides/future");
}

#[test]
fn c1_16_duplicate_keys_rejected_with_pointer() {
    let t = text(&ui_fields());
    let dup_root = t.replacen("\"formatVersion\"", "\"format\":\"sgenaxis.design\",\"formatVersion\"", 1);
    assert_prefix(dup_root, "DESIGN_CODEC_DUPLICATE_KEY:/format");
    let dup_props = t.replacen(
        "\"name\":\"Play\"",
        "\"name\":\"Play\",\"custom\":1,\"custom\":2",
        1,
    );
    assert_prefix(dup_props, "DESIGN_CODEC_DUPLICATE_KEY:/nodes/1/props/custom");
}

#[test]
fn c1_17_unsafe_integer_rejected() {
    assert_prefix(
        with_node1_custom("9007199254740993"),
        "DESIGN_NUMBER_UNREPRESENTABLE:/nodes/1/props/customNumber",
    );
}

#[test]
fn c1_17b_overflow_underflow_and_wide_integers_rejected() {
    for tok in ["18446744073709551616", "1e400", "1e-400", "-9007199254740992", "90071992547409910e-1"] {
        let r = parse_design_json(&with_node1_custom(tok));
        if tok == "90071992547409910e-1" {
            assert!(r.is_ok(), "exactly 9007199254740991 must be accepted");
        } else {
            let m = err_text(r);
            assert!(
                m.starts_with("DESIGN_NUMBER_UNREPRESENTABLE:/nodes/1/props/customNumber"),
                "{tok}: {m}"
            );
        }
    }
}

#[test]
fn c1_18_precision_losing_decimal_rejected() {
    assert_prefix(
        with_node1_custom("0.100000000000000000000000000001"),
        "DESIGN_NUMBER_UNREPRESENTABLE:/nodes/1/props/customNumber",
    );
}

#[test]
fn c1_19_safe_spellings_keep_value() {
    let cases = [
        ("-0", json!(0)),
        ("1.00", json!(1)),
        ("1E+03", json!(1000)),
        ("0.5", json!(0.5)),
        ("0.1", json!(0.1)),
        ("9007199254740991", json!(9007199254740991_i64)),
        ("-9007199254740991", json!(-9007199254740991_i64)),
    ];
    for (tok, want) in cases {
        let (_, out) = roundtrip(&with_node1_custom(tok));
        assert_eq!(out["nodes"][1]["props"]["customNumber"], want, "token {tok}");
    }
}

#[test]
fn c1_19b_guide_and_grid_numbers_are_guarded() {
    let mut v = text(&ui_fields());
    v = v.replacen("\"gridSize\":8", "\"gridSize\":9007199254740993", 1);
    assert_prefix(v, "DESIGN_NUMBER_UNREPRESENTABLE:/meta/gridSize");
    let t = text(&ui_fields()).replacen("[12,144]", "[12,0.100000000000000000000000000001]", 1);
    assert_prefix(t, "DESIGN_NUMBER_UNREPRESENTABLE:/meta/guides/v/1");
}

#[test]
fn c1_20_product_pass_true_rejected() {
    let mut v = ui_fields();
    v["product_pass"] = json!(true);
    let m = parse_err(&text(&v));
    assert!(m.contains("product_pass"), "{m}");
}

fn pad_to(raw: &str, total: usize) -> String {
    assert!(raw.len() <= total);
    format!("{raw}{}", " ".repeat(total - raw.len()))
}

#[test]
fn c1_21_input_byte_cap() {
    let raw = text(&ui_fields());
    for n in [MAX_BYTES - 1, MAX_BYTES] {
        assert!(parse_design_json(&pad_to(&raw, n)).is_ok(), "{n}");
    }
    let m = parse_err(&pad_to(&raw, MAX_BYTES + 1));
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT::input_bytes");
}

/// `deep` value sits at depth 4 (root 0, nodes 1, node 2, props 3); `leaf_depth` is the scalar.
fn deep_props(leaf_depth: usize) -> String {
    let arrays = leaf_depth - 4;
    let deep = format!("{}0{}", "[".repeat(arrays), "]".repeat(arrays));
    let t = text(&ui_fields());
    t.replacen("\"name\":\"Form\"", &format!("\"name\":\"Form\",\"deep\":{deep}"), 1)
}

#[test]
fn c1_22_depth_boundary() {
    for d in [63, 64] {
        assert!(parse_design_json(&deep_props(d)).is_ok(), "depth {d}");
    }
    for d in [65, 129] {
        let m = parse_err(&deep_props(d));
        assert!(
            m.starts_with("DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/deep/") && m.ends_with(":depth"),
            "depth {d}: {m}"
        );
    }
}

fn count_values(v: &Value) -> usize {
    1 + match v {
        Value::Array(a) => a.iter().map(count_values).sum(),
        Value::Object(o) => o.values().map(count_values).sum(),
        _ => 0,
    }
}

fn props_with(key: &str, value: Value) -> String {
    with_node0_props(json!({ key: value }))
}

#[test]
fn c1_23_value_nodes_boundary() {
    let base = count_values(&serde_json::from_str::<Value>(&props_with("pad", json!([]))).unwrap());
    for (total, ok) in [(99_999, true), (100_000, true), (100_001, false)] {
        let pad = vec![Value::Null; total - base];
        let raw = props_with("pad", Value::Array(pad));
        assert_eq!(count_values(&serde_json::from_str::<Value>(&raw).unwrap()), total, "fixture");
        if ok {
            assert!(parse_design_json(&raw).is_ok(), "{total}");
        } else {
            let m = parse_err(&raw);
            // serde_json emits keys sorted, so `/selection` is the 100001st value in source order.
            assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT:/selection:value_nodes");
        }
    }
}

#[test]
fn c1_23_string_bytes_boundary() {
    for n in [MAX_STRING - 1, MAX_STRING] {
        let (doc, _) = roundtrip(&props_with("k", json!("x".repeat(n))));
        assert_eq!(doc.nodes[0].props["k"].as_str().unwrap().len(), n);
    }
    let m = parse_err(&props_with("k", json!("x".repeat(MAX_STRING + 1))));
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/k:string_bytes");
}

fn number_token_doc(len: usize) -> String {
    let token = format!("0.5{}", "0".repeat(len - 3));
    text(&ui_fields()).replacen("\"name\":\"Form\"", &format!("\"name\":\"Form\",\"n\":{token}"), 1)
}

#[test]
fn c1_23_number_token_boundary() {
    for n in [4095, 4096] {
        let (_, out) = roundtrip(&number_token_doc(n));
        assert_eq!(out["nodes"][0]["props"]["n"], json!(0.5), "len {n}");
    }
    // R11
    let m = parse_err(&number_token_doc(4097));
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/n:number_token_bytes");
}

#[test]
fn c1_24_codec_is_pure_and_failure_leaves_inputs_untouched() {
    let raw = text(&ui_fields());
    let snapshot = raw.clone();
    let doc = parse_design_json(&raw).unwrap();
    let doc_snapshot = doc.clone();
    let _ = serialize_design(&doc).unwrap();
    assert_eq!(doc, doc_snapshot);
    let mut bad = ui_fields();
    bad["futureRoot"] = json!(1);
    let bad_raw = text(&bad);
    let bad_snapshot = bad_raw.clone();
    assert!(parse_design_json(&bad_raw).is_err());
    assert_eq!(bad_raw, bad_snapshot);
    assert_eq!(raw, snapshot);
}

// ---- Correction recipes R01..R12 -------------------------------------------------------------

/// Typed doc whose pretty serialization is exactly `target` bytes (props p00..p16 padded with `x`).
fn output_doc(target: usize) -> DesignDoc {
    let mut doc = parse_design_json(&text(&ui_fields())).unwrap();
    doc.nodes.truncate(1);
    doc.selection = None;
    let props = &mut doc.nodes[0].props;
    for i in 0..17 {
        props.insert(format!("p{i:02}"), json!(""));
    }
    let base = serde_json::to_string_pretty(&doc).unwrap().len();
    let mut remaining = target - base;
    for i in 0..17 {
        let take = remaining.min(MAX_STRING);
        doc.nodes[0].props.insert(format!("p{i:02}"), json!("x".repeat(take)));
        remaining -= take;
    }
    assert_eq!(remaining, 0, "fixture cannot reach target");
    // fixture precheck: shadow serializer reaches the exact target
    assert_eq!(serde_json::to_string_pretty(&doc).unwrap().len(), target, "fixture");
    doc
}

#[test]
fn r01_r02_output_cap_accepts_up_to_max() {
    for target in [MAX_BYTES - 1, MAX_BYTES] {
        let out = serialize_design(&output_doc(target)).expect("within cap");
        assert_eq!(out.len(), target);
        assert!(!out.ends_with('\n'));
    }
}

#[test]
fn r03_output_cap_rejects_over_max() {
    let m = match serialize_design(&output_doc(MAX_BYTES + 1)) {
        Err(HostError::Settings(m)) => m,
        other => panic!("expected output cap rejection, got {other:?}"),
    };
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT::output_bytes");
}

#[test]
fn r04_long_key_value_pointer_escaped() {
    let m = parse_err(&props_with("a/b~c", json!("x".repeat(MAX_STRING + 1))));
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/a~1b~0c:string_bytes");
}

#[test]
fn r05_r06_multibyte_string_counts_decoded_utf8() {
    let ok = "é".repeat(MAX_STRING / 2);
    let (doc, _) = roundtrip(&props_with("k", json!(ok.clone())));
    assert_eq!(doc.nodes[0].props["k"].as_str().unwrap(), ok);
    let m = parse_err(&props_with("k", json!(format!("{ok}x"))));
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/k:string_bytes");
}

#[test]
fn r07_escaped_and_literal_keys_are_duplicates() {
    let t = text(&ui_fields()).replacen(
        "\"name\":\"Form\"",
        "\"name\":\"Form\",\"a\":1,\"\\u0061\":2",
        1,
    );
    assert_prefix(t, "DESIGN_CODEC_DUPLICATE_KEY:/nodes/0/props/a");
}

#[test]
fn r08_depth_wins_over_value_nodes_at_same_value() {
    // Document layout puts `deep` last so its scalar is the final value in source order.
    let deep = format!("{}0{}", "[".repeat(61), "]".repeat(61));
    let pad = vec!["null"; 99_924].join(",");
    let raw = format!(
        "{{\"format\":\"sgenaxis.design\",\"formatVersion\":1,\"meta\":{{}},\"selection\":null,\"product_pass\":false,\"nodes\":[{{\"id\":\"n\",\"type\":\"Form\",\"bddHint\":\"\",\"tddHint\":\"\",\"behaviorHints\":[],\"props\":{{\"pad\":[{pad}],\"deep\":{deep}}}}}]}}"
    );
    let tree: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(count_values(&tree), 100_001, "fixture: leaf is value #100001");
    let m = parse_err(&raw);
    let ptr = format!("/nodes/0/props/deep{}", "/0".repeat(61));
    assert_eq!(m, format!("DESIGN_CODEC_RESOURCE_LIMIT:{ptr}:depth"));
}

#[test]
fn r09_input_bytes_wins_over_unknown_field() {
    let mut v = ui_fields();
    v["futureRoot"] = json!(1);
    let m = parse_err(&pad_to(&text(&v), MAX_BYTES + 1));
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT::input_bytes");
}

#[test]
fn r10_source_order_first_error_resource_beats_earlier_unknown() {
    let t = text(&ui_fields()).replacen(
        "\"formatVersion\"",
        "\"futureRoot\":1,\"formatVersion\"",
        1,
    );
    let big = "x".repeat(MAX_STRING + 1);
    let t = t.replacen("\"name\":\"Form\"", &format!("\"name\":\"Form\",\"k\":\"{big}\""), 1);
    let m = parse_err(&t);
    assert_eq!(m, "DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/k:string_bytes");
}

#[test]
fn r12_long_key_reports_member_pointer() {
    let key = "k".repeat(MAX_STRING + 1);
    let t = text(&ui_fields()).replacen("\"name\":\"Form\"", &format!("\"name\":\"Form\",\"{key}\":null"), 1);
    let m = parse_err(&t);
    assert_eq!(m, format!("DESIGN_CODEC_RESOURCE_LIMIT:/nodes/0/props/{key}:string_bytes"));
}

#[test]
fn serialize_emits_two_space_pretty_lf_no_trailing_newline_and_omits_none() {
    let doc = parse_design_json(&text(&baseline())).unwrap();
    let out = serialize_design(&doc).unwrap();
    assert!(out.starts_with("{\n  \"format\": \"sgenaxis.design\""));
    assert!(!out.contains('\r') && !out.ends_with('\n'));
    assert!(!out.contains("gridSize") && !out.contains("scope") && !out.contains("uiExclusive"));
}

#[test]
fn c1_19c_serializer_spelling_decides_decimal_equality() {
    // `.2` and `.3` parse to the same f64, but the serializer emits `.2`: only `.2` keeps its value.
    let (_, out) = roundtrip(&with_node1_custom("1295921725052743.2"));
    assert_eq!(out["nodes"][1]["props"]["customNumber"].to_string(), "1295921725052743.2");
    assert_prefix(
        with_node1_custom("1295921725052743.3"),
        "DESIGN_NUMBER_UNREPRESENTABLE:/nodes/1/props/customNumber",
    );
}
