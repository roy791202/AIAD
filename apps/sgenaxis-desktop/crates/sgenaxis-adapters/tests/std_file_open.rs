//! The system open function opens exactly the file it is given, whatever its path.
//!
//! Only one test may live in this file. The file being opened is a copy of this very
//! program: started without arguments it runs this one test again, sees that it is a copy,
//! writes a marker file beside itself and ends.
#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eluslot_adapters::StdFileOpen;
use eluslot_ports::FileOpenPort;

const COPY: &str = "marker copy.exe";
const MARKER: &str = "opened.txt";

struct TempFolder(PathBuf);
impl Drop for TempFolder {
    fn drop(&mut self) {
        // A copy may still be ending; Windows keeps its file until then.
        let until = Instant::now() + Duration::from_secs(20);
        while fs::remove_dir_all(&self.0).is_err() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn markers(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            markers(&path, found);
        } else if path.file_name().unwrap() == MARKER {
            found.push(path);
        }
    }
}

#[test]
fn system_open_opens_only_the_given_file() {
    let me = std::env::current_exe().unwrap();
    if me.file_name().unwrap() == COPY {
        fs::write(me.with_file_name(MARKER), "opened").unwrap();
        return;
    }

    let base = std::env::temp_dir().join(format!("eluslot-file-open-{}", std::process::id()));
    fs::create_dir_all(&base).unwrap();
    let base = TempFolder(base);
    let names = [
        "plain",
        "R&D",
        "a & b",
        "100%",
        "%TEMP%",
        "a^b",
        "wow!",
        "one, two",
        "copy (2)",
        "two  spaces",
        "中文 專案",
        "R&D ^%!,(混合) 1",
    ];
    // Every copy is there before the first one opens, so a wrong target would show.
    for name in names {
        fs::create_dir(base.0.join(name)).unwrap();
        fs::copy(&me, base.0.join(name).join(COPY)).unwrap();
    }

    let mut expected = Vec::new();
    for name in names {
        let folder = base.0.join(name);
        // The resolved form of the path is what the application passes.
        let file = folder.join(COPY).canonicalize().unwrap();
        StdFileOpen
            .open_file(file.to_str().unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        expected.push(folder.join(MARKER));
        let until = Instant::now() + Duration::from_secs(60);
        while !folder.join(MARKER).is_file() {
            assert!(Instant::now() < until, "{name}: the file was not opened");
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut found = Vec::new();
        markers(&base.0, &mut found);
        found.sort();
        expected.sort();
        assert_eq!(found, expected, "{name}: only the given file is opened");
    }

    // What is not an existing file is refused with a reason.
    let missing = base.0.join("missing.html");
    let folder = base.0.join("plain");
    for (path, reason) in [
        (missing.to_str().unwrap(), "not found"),
        (folder.to_str().unwrap(), "not a file"),
        ("plain\\page.html", "absolute"),
        ("", "absolute"),
    ] {
        let error = StdFileOpen.open_file(path).unwrap_err().to_string();
        assert!(error.contains(reason), "{path}: {error}");
    }
}
