//! Layered dependency check: inner layers must not reference outer ones.
use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn offending_lines(layer: &str, forbidden: &[&str]) -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(layer);
    assert!(root.is_dir(), "layer dir missing: {}", root.display());
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    assert!(!files.is_empty(), "layer {layer} has no files");
    let mut hits = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("read file");
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if forbidden.iter().any(|f| code.contains(f)) {
                hits.push(format!("{}:{}: {}", file.display(), i + 1, line.trim()));
            }
        }
    }
    hits
}

#[test]
fn s_alert_layering_core_does_not_import_adapters() {
    let hits = offending_lines(
        "core",
        &[
            "adapters",
            "crate::app",
            "crate::ports",
            "std::fs",
            "std::net",
            "std::process",
        ],
    );
    assert!(hits.is_empty(), "core must be pure: {hits:#?}");
}

#[test]
fn s_alert_layering_ports_do_not_import_adapters() {
    let hits = offending_lines(
        "ports",
        &[
            "adapters",
            "crate::app",
            "std::fs",
            "std::net",
            "std::process",
        ],
    );
    assert!(hits.is_empty(), "ports define contracts only: {hits:#?}");
}

#[test]
fn s_alert_layering_app_does_not_import_adapters() {
    let hits = offending_lines("app", &["adapters"]);
    assert!(hits.is_empty(), "app depends on ports+core only: {hits:#?}");
}
