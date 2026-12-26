//! Works out which version of the program is built (D-P3-12), for `src/fingerprint.rs`: the
//! SHA-256 of the sources of the engine, of this crate and of what they depend on. A grant
//! names it, so none outlives a change of the program.
//!
//! **What it covers**
//! - every file of the crates `authority` and `authority-runner`, this one included, but for
//!   their folders `tests`, which are not part of the program, and `settings`, whose policy
//!   file has a digest of its own;
//! - every package that these two depend on, directly or not, as `Cargo.lock` lists it: name,
//!   version, source and checksum. The checksum is the SHA-256 of its sources, and Cargo
//!   checks it.
//!
//! **What it does not cover**: the compiler, its settings, and which optional parts of a
//! dependency are switched on.
//!
//! **How**: the files in the order of their paths, then the packages in that of their names,
//! versions and sources, all by their bytes. Each part is hashed after its length as eight bytes, the highest first. For a
//! file the parts are `file`, its path from `crates/` with `/`, and its content with every
//! line ending in LF alone, because Git may check it out either way. For a package they are
//! `package`, name, version, source and checksum.
//!
//! If anything of this is not clear, there is no fingerprint, and the program lets nothing
//! through.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// The two whose files are covered; they are in `Cargo.lock` without a checksum.
const OURS: [(&str, &str); 2] = [
    ("authority", "eluslot-authority"),
    ("authority-runner", "eluslot-authority-runner"),
];
const LEFT_OUT: [&str; 2] = ["settings", "tests"];

fn main() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for (folder, _) in OURS {
        println!("cargo:rerun-if-changed={}", crates.join(folder).display());
    }
    println!("cargo:rerun-if-changed={}", lock_of(&crates).display());
    let fingerprint = fingerprint(&crates).unwrap_or_else(|why| {
        println!("cargo:warning=no fingerprint, so nothing will be let through: {why}");
        String::new()
    });
    println!("cargo:rustc-env=AUTHORITY_LOOP_FINGERPRINT={fingerprint}");
}

/// `crates` is the folder that both crates are in; `Cargo.lock` is right above it.
pub fn fingerprint(crates: &Path) -> Result<String, String> {
    let mut files = BTreeMap::new();
    for (folder, _) in OURS {
        for entry in entries(&crates.join(folder))? {
            if !LEFT_OUT.contains(&entry.as_str()) {
                collect(crates, &format!("{folder}/{entry}"), &mut files)?;
            }
        }
    }
    let lock = text(&lock_of(crates))?;

    let mut hash = Sha256::new();
    for (path, content) in &files {
        add(&mut hash, &["file", path, content]);
    }
    for package in dependencies(&lock)? {
        let Package {
            name,
            version,
            source,
            checksum,
            ..
        } = package;
        add(&mut hash, &["package", name, version, source, checksum]);
    }
    let digest = hash.finalize();
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn lock_of(crates: &Path) -> std::path::PathBuf {
    crates.join("../Cargo.lock")
}

fn add(hash: &mut Sha256, parts: &[&str]) {
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
}

fn collect(crates: &Path, path: &str, files: &mut BTreeMap<String, String>) -> Result<(), String> {
    let full = crates.join(path);
    let kind = fs::symlink_metadata(&full).map_err(|_| format!("{path} cannot be read"))?;
    if kind.is_dir() {
        for entry in entries(&full)? {
            collect(crates, &format!("{path}/{entry}"), files)?;
        }
    } else if kind.is_file() {
        files.insert(path.to_owned(), text(&full)?);
    } else {
        // What a link leads to may be changed without being noticed here.
        return Err(format!("{path} is not a file"));
    }
    Ok(())
}

fn entries(folder: &Path) -> Result<Vec<String>, String> {
    let unreadable = || format!("{} cannot be read", folder.display());
    let entries = fs::read_dir(folder).map_err(|_| unreadable())?;
    entries
        .map(|entry| {
            let name = entry.map_err(|_| unreadable())?.file_name();
            name.into_string().map_err(|_| unreadable())
        })
        .collect()
}

fn text(file: &Path) -> Result<String, String> {
    let text = fs::read_to_string(file);
    let text = text.map_err(|_| format!("{} cannot be read", file.display()))?;
    Ok(text.replace("\r\n", "\n"))
}

/// One entry of `Cargo.lock`. What is not there is empty.
#[derive(Default, PartialEq, Eq, PartialOrd, Ord)]
struct Package<'a> {
    name: &'a str,
    version: &'a str,
    source: &'a str,
    checksum: &'a str,
    needs: Vec<&'a str>,
}

/// Everything that this crate needs, without the two whose files are covered.
fn dependencies(lock: &str) -> Result<BTreeSet<Package<'_>>, String> {
    let packages = packages(lock);
    let mut wanted = vec![OURS[1].1];
    let mut found: BTreeSet<usize> = BTreeSet::new();
    while let Some(need) = wanted.pop() {
        let at = the_one(&packages, need)?;
        if found.insert(at) {
            wanted.extend(&packages[at].needs);
        }
    }
    let mut listed: Vec<Option<Package<'_>>> = packages.into_iter().map(Some).collect();
    let found = found.into_iter().filter_map(|at| listed[at].take());
    let others: BTreeSet<_> = found
        .filter(|p| !p.source.is_empty() || OURS.iter().all(|(_, name)| *name != p.name))
        .collect();
    for package in &others {
        if [package.version, package.source, package.checksum].contains(&"") {
            return Err(format!("the source of {} is not known", package.name));
        }
    }
    Ok(others)
}

/// The package that is meant by `name`, `name version` or `name version (source)`.
fn the_one(packages: &[Package<'_>], need: &str) -> Result<usize, String> {
    let mut parts = need.splitn(3, ' ');
    let name = parts.next();
    let version = parts.next();
    let source = parts.next().map(|s| s.trim_matches(['(', ')']));
    let mut fitting = (0..packages.len()).filter(|at| {
        let package = &packages[*at];
        Some(package.name) == name
            && version.map_or(true, |v| v == package.version)
            && source.map_or(true, |s| s == package.source)
    });
    match (fitting.next(), fitting.next()) {
        (Some(at), None) => Ok(at),
        _ => Err(format!("it is not clear what {need} is")),
    }
}

/// `Cargo.lock` is always written by Cargo, one value or one list entry on each line.
fn packages(lock: &str) -> Vec<Package<'_>> {
    let mut packages: Vec<Package<'_>> = Vec::new();
    let mut is_package = false;
    for line in lock.lines() {
        if line.starts_with('[') {
            is_package = line == "[[package]]";
            if is_package {
                packages.push(Package::default());
            }
        }
        let Some(package) = packages.last_mut().filter(|_| is_package) else {
            continue;
        };
        if let Some(need) = line.strip_prefix(" \"") {
            package.needs.push(need.trim_end_matches(['"', ',']));
        } else if let Some((field, value)) = line.split_once(" = ") {
            let value = value.trim_matches('"');
            match field {
                "name" => package.name = value,
                "version" => package.version = value,
                "source" => package.source = value,
                "checksum" => package.checksum = value,
                _ => {}
            }
        }
    }
    packages
}
