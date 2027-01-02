//! Files that the programs of a workflow load without being told to: settings that they look
//! for in the folders above, and what Python finds in the root of the repository. The list of
//! folders cannot hold them, because it has no single files. So each of them has to be the
//! one of `main`, or not to be there as it is not there.
use crate::platform::Tree;
use crate::text::folded;
use std::collections::{BTreeMap, BTreeSet};

/// In the root, as a file or as a folder with all that is in it.
const NAMES: [&str; 46] = [
    // Python and its tests
    "pytest.ini",
    ".pytest.ini",
    "pytest.toml",
    ".pytest.toml",
    "pyproject.toml",
    "tox.ini",
    "setup.cfg",
    "pyvenv.cfg",
    "__pycache__",
    // Cargo and the compiler
    ".cargo",
    "cargo.toml",
    "cargo.lock",
    "rust-toolchain",
    "rust-toolchain.toml",
    "rustfmt.toml",
    ".rustfmt.toml",
    "clippy.toml",
    ".clippy.toml",
    // Node
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    ".npmrc",
    "binding.gyp",
    "node_modules",
    "node.js",
    "npm.js",
    "npx.js",
    // .NET and WiX
    "nuget.config",
    "global.json",
    "dotnet-tools.json",
    ".config",
    "directory.build.props",
    "directory.build.targets",
    "directory.build.rsp",
    "directory.packages.props",
    ".wix",
    // Git, when it writes the files
    ".gitattributes",
    ".gitmodules",
    ".lfsconfig",
    // programs that Windows would start by name from there
    "python.exe",
    "python3.exe",
    "cargo.exe",
    "rustc.exe",
    "node.exe",
    "dotnet.exe",
    "git.exe",
];

/// Python takes a file with such an ending in the root for a module.
const MODULES: [&str; 6] = [".py", ".pyw", ".pyc", ".pyd", ".so", ".pth"];

/// What the gates are about, and the documents. Neither can stand for a module that is
/// loaded, whatever is added in there.
const NEVER: [&str; 2] = ["apps", "docs"];

pub(crate) struct Loaded {
    /// The folders in the root of `main`. Another one would be a new package for Python.
    known: BTreeSet<String>,
}

impl Loaded {
    pub(crate) fn of(main: &Tree) -> Self {
        let in_the_root = main.folders.iter().filter(|folder| !folder.contains('/'));
        Self {
            known: in_the_root.map(|folder| folded(folder)).collect(),
        }
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        let path = folded(path);
        let first = path.split('/').next().unwrap_or_default();
        let is_module = |file: &str| MODULES.iter().any(|ending| file.ends_with(ending));
        NAMES.contains(&first)
            || match path.contains('/') {
                true => !self.known.contains(first) && !NEVER.contains(&first),
                false => is_module(first),
            }
    }

    /// All of them that are there, and everything else in the root that is not a plain file:
    /// it can lead to a folder.
    pub(crate) fn all_of(&self, tree: &Tree) -> BTreeMap<String, (String, String)> {
        let files = tree.files.iter().filter(|(path, (mode, _))| {
            let is_plain = matches!(&**mode, "100644" | "100755");
            self.has(path) || (!is_plain && !path.contains('/'))
        });
        files.map(|(p, c)| (p.clone(), c.clone())).collect()
    }
}
