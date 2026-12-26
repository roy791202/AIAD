//! Product code opens files through `FileOpenPort`, the open function of the system.

use std::fs;
use std::path::{Path, PathBuf};

const SHELLS: [&str; 6] = ["cmd", "powershell", "pwsh", "sh", "bash", "wscript"];

/// The text without its test modules.
fn product_text(text: &str) -> String {
    let mut out = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let test_only = line.starts_with("#[cfg(test)]") || line.starts_with("#[cfg(all(test");
        if test_only
            && lines
                .peek()
                .is_some_and(|l| l.starts_with("mod ") && l.ends_with('{'))
        {
            for inner in lines.by_ref() {
                if inner == "}" {
                    break;
                }
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn shell_calls(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for part in product_text(text).split("Command::new(").skip(1) {
        let Some(program) = part.trim_start().strip_prefix('"') else {
            continue;
        };
        let program = program.split('"').next().unwrap_or("").to_ascii_lowercase();
        let program = program.trim_end_matches(".exe");
        if SHELLS.contains(&program) {
            found.push(program.to_string());
        }
    }
    found
}

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn product_code_opens_files_through_the_port() {
    let desktop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&desktop.join("src-tauri/src"), &mut files);
    for entry in fs::read_dir(desktop.join("crates")).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files
        .iter()
        .any(|f| f.ends_with("src-tauri/src/commands.rs")));
    let found: Vec<_> = files
        .iter()
        .flat_map(|file| {
            shell_calls(&fs::read_to_string(file).unwrap())
                .into_iter()
                .map(move |program| format!("{}: {program}", file.display()))
        })
        .collect();
    assert!(found.is_empty(), "use FileOpenPort: {found:#?}");
}

#[test]
fn the_scan_reads_product_code_and_leaves_test_modules_out() {
    let call = r#"Command::new("cmd")"#;
    assert_eq!(
        shell_calls(&format!("fn a() {{\n    {call};\n}}\n")),
        ["cmd"]
    );
    assert_eq!(
        shell_calls("Command::new(\n        \"PowerShell.exe\",\n    )"),
        ["powershell"]
    );
    assert!(shell_calls(r#"Command::new("git")"#).is_empty());
    let module = format!("#[cfg(test)]\nmod tests {{\n    {call};\n}}\n");
    assert!(shell_calls(&module).is_empty());
    assert_eq!(
        shell_calls(&format!("{module}fn b() {{ {call} }}\n")),
        ["cmd"]
    );
}
