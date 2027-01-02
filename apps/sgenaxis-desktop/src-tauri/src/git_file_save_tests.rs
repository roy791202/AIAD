//! Only repositories in a temporary folder, with the real adapters.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use eluslot_adapters::{StdFileSystem, StdGit, StdGitWrite};
use eluslot_ports::{GitWriteApproval, GitWritePort};

use super::*;
use links::link_folder;

struct Repo(PathBuf);

// The attribute and the block mark the command for the check of the opened programs.
#[cfg(test)]
mod links {
    use std::path::Path;

    #[cfg(windows)]
    pub fn link_folder(link: &Path, target: &Path) {
        let mut command = std::process::Command::new("cmd");
        let done = command.args(["/c", "mklink", "/J"]).args([link, target]);
        let done = done.output().unwrap();
        assert!(done.status.success(), "{done:?}");
    }
    #[cfg(unix)]
    pub fn link_folder(link: &Path, target: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    fn new() -> Self {
        let name = format!("eluslot-git-save-{}", uuid::Uuid::new_v4());
        let repo = Self(std::env::temp_dir().join(name));
        fs::create_dir_all(&repo.0).unwrap();
        repo.git(&["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo
    }

    fn try_git(&self, args: &[&str]) -> Option<String> {
        let mut command = Command::new("git");
        let out = command.arg("-C").arg(&self.0).args(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        out.status.success().then_some(text)
    }

    fn git(&self, args: &[&str]) -> String {
        self.try_git(args).unwrap_or_else(|| panic!("git {args:?}"))
    }

    /// Puts these entries, as `git ls-files -s -z` gives them, into the index.
    fn index(&self, entries: &str) {
        let mut command = Command::new("git");
        command.arg("-C").arg(&self.0);
        command.args(["update-index", "-z", "--index-info"]);
        let mut running = command.stdin(Stdio::piped()).spawn().unwrap();
        let mut input = running.stdin.take().unwrap();
        input.write_all(entries.as_bytes()).unwrap();
        drop(input);
        assert!(running.wait().unwrap().success());
    }

    fn write(&self, rel: &str, contents: impl AsRef<[u8]>) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn read(&self, rel: &str) -> Vec<u8> {
        fs::read(self.0.join(rel)).unwrap()
    }

    /// A merge that stopped at these files; `keep.txt` is not one of them.
    fn conflict(files: &[&str]) -> Self {
        let repo = Self::new();
        let commit = |text: &str| {
            files.iter().for_each(|rel| repo.write(rel, text));
            repo.git(&["add", "-A"]);
            repo.git(&["commit", "-q", "-m", "x"]);
        };
        repo.write("keep.txt", "keep\n");
        commit("base\n");
        repo.git(&["checkout", "-q", "-b", "other"]);
        commit("theirs\n");
        repo.git(&["checkout", "-q", "main"]);
        commit("ours\n");
        assert!(repo.try_git(&["merge", "-q", "other"]).is_none());
        repo
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    /// As `git ls-files -u` gives it.
    fn unmerged(&self) -> String {
        self.git(&["ls-files", "-u", "-z"])
    }

    /// Both the save and the staging of this file are refused; the repository stays.
    fn name_refused(&self, rel: &str, beside: &str) {
        let (unmerged, before) = (self.unmerged(), self.read(beside));
        assert!(unmerged.contains(&format!("\t{rel}\0")), "{unmerged:?}");
        let seen = self.digest(beside);
        for text in [Some("done\n"), None] {
            let error = self.save(rel, seen.as_deref(), text).unwrap_err();
            assert!(error.contains("空白"), "{rel:?}: {error}");
        }
        let staged =
            StdGitWrite::new().conflict_save(self.path(), rel, GitWriteApproval::granted());
        let error = staged.unwrap_err().to_string();
        assert!(error.contains("空白"), "{rel:?}: {error}");
        assert_eq!(self.read(beside), before);
        assert_eq!(self.unmerged(), unmerged);
        assert!(!self.copies().exists());
    }

    fn with<T>(&self, action: impl FnOnce(GitFiles) -> T) -> T {
        action(GitFiles {
            git: &StdGit::new(),
            fs: &StdFileSystem,
            current_root: Some(self.path()),
            repo: self.path(),
        })
    }

    fn save(
        &self,
        rel: &str,
        seen: Option<&str>,
        text: Option<&str>,
    ) -> Result<Option<String>, String> {
        self.with(|files| files.save_conflict(rel, seen, text))
    }

    fn ignore(&self, seen: Option<&str>, text: &str) -> Result<Option<String>, String> {
        self.with(|files| files.save_ignore(seen, text))
    }

    fn digest(&self, rel: &str) -> Option<String> {
        Some(source_sha256(&self.read(rel)))
    }

    fn copies(&self) -> PathBuf {
        self.0.join(".git").join("eluslot-backups")
    }

    /// The save is refused for `reason`, the file stays and there is no copy.
    fn refused(&self, rel: &str, seen: Option<&str>, text: &str, reason: &str) {
        let before = fs::read(self.0.join(rel)).ok();
        let error = self.save(rel, seen, Some(text)).unwrap_err();
        assert!(error.contains(reason), "{rel}: {error}");
        assert_eq!(fs::read(self.0.join(rel)).ok(), before, "{rel}");
        assert!(!self.copies().exists(), "{rel}");
    }
}

#[test]
fn a_result_replaces_what_the_user_has_seen_and_can_be_staged() {
    for rel in ["a.txt", "src/deep/中文 檔.txt"] {
        let repo = Repo::conflict(&[rel]);
        let marked = repo.read(rel);
        assert!(marked.starts_with(b"<<<<<<<"));
        let seen = repo.digest(rel);
        let copy = repo.save(rel, seen.as_deref(), Some("done\n")).unwrap();
        assert_eq!(repo.read(rel), b"done\n");
        let copy = PathBuf::from(copy.unwrap());
        assert_eq!(fs::read(&copy).unwrap(), marked);
        assert!(copy.starts_with(repo.copies()), "{copy:?}");
        let write = StdGitWrite::new();
        let staged = write.conflict_save(repo.path(), rel, GitWriteApproval::granted());
        staged.unwrap();
        assert_eq!(repo.git(&["ls-files", "-u"]), "");
        repo.git(&["add", "-A"]);
        let listed = repo.git(&["ls-files"]);
        assert!(!listed.contains("eluslot-backups"), "{listed}");
    }
}

#[test]
fn a_file_that_somebody_else_changed_stays_until_its_new_version_is_named() {
    let repo = Repo::conflict(&["a.txt"]);
    let seen = repo.digest("a.txt");
    repo.write("a.txt", "from another editor\n");
    for old in [seen.as_deref(), None, Some("")] {
        repo.refused("a.txt", old, "mine\n", DOCUMENT_CHANGED);
    }
    let now = repo.digest("a.txt");
    let copy = repo.save("a.txt", now.as_deref(), Some("mine\n")).unwrap();
    assert_eq!(fs::read(copy.unwrap()).unwrap(), b"from another editor\n");
    assert_eq!(repo.read("a.txt"), b"mine\n");

    fs::remove_file(repo.0.join("a.txt")).unwrap();
    let error = repo.save("a.txt", now.as_deref(), Some("again\n"));
    assert!(error.unwrap_err().contains(DOCUMENT_CHANGED));
    assert!(!repo.0.join("a.txt").exists());
    assert_eq!(repo.save("a.txt", None, Some("again\n")).unwrap(), None);
    assert_eq!(repo.read("a.txt"), b"again\n");
}

#[test]
fn only_a_conflicted_file_of_the_current_project_is_written() {
    let repo = Repo::conflict(&["a.txt"]);
    let keep = repo.digest("keep.txt");
    repo.refused("keep.txt", keep.as_deref(), "x\n", "不在衝突狀態");
    repo.refused("new.txt", None, "x\n", "不在衝突狀態");
    let config = repo.digest(".git/config");
    repo.refused(".git/config", config.as_deref(), "x\n", ".git");
    repo.refused("../outside.txt", None, "x\n", "相對路徑");

    let seen = repo.digest("a.txt");
    let other = Repo::new();
    for (current, reason) in [
        (Some(other.path()), "不是目前開啟的專案"),
        (None, "尚未開啟專案"),
    ] {
        let git = StdGit::new();
        let files = || GitFiles {
            git: &git,
            fs: &StdFileSystem,
            current_root: current,
            repo: repo.path(),
        };
        let before = repo.read("a.txt");
        for text in [Some("x\n"), None] {
            let error = files().save_conflict("a.txt", seen.as_deref(), text);
            assert!(error.unwrap_err().contains(reason));
        }
        assert!(files()
            .save_ignore(None, "x\n")
            .unwrap_err()
            .contains(reason));
        assert_eq!(repo.read("a.txt"), before);
        assert!(!repo.0.join(".gitignore").exists());
    }
}

#[test]
fn a_text_with_markers_is_not_written_and_an_empty_one_is() {
    let repo = Repo::conflict(&["a.txt"]);
    let seen = repo.digest("a.txt");
    let marked = String::from_utf8(repo.read("a.txt")).unwrap();
    repo.refused("a.txt", seen.as_deref(), &marked, "衝突標記");
    assert_eq!(repo.save("a.txt", seen.as_deref(), None).unwrap(), None);
    assert_eq!(repo.read("a.txt"), marked.as_bytes(), "no text: it stays");
    repo.save("a.txt", seen.as_deref(), Some("")).unwrap();
    assert_eq!(repo.read("a.txt"), b"");
}

#[test]
fn line_endings_and_mark_of_the_file_stay() {
    let repo = Repo::conflict(&["a.txt"]);
    repo.write(".gitignore", "x\r\n");
    for (file, expected) in [
        ("\u{feff}a\r\nb\r\n", "\u{feff}甲\r\n乙\r\n"),
        ("a\nb\n", "甲\n乙\n"),
    ] {
        repo.write("a.txt", file);
        let seen = repo.digest("a.txt");
        repo.save("a.txt", seen.as_deref(), Some("甲\n乙\n"))
            .unwrap();
        assert_eq!(repo.read("a.txt"), expected.as_bytes());
        repo.write(".gitignore", file);
        let seen = repo.digest(".gitignore");
        repo.ignore(seen.as_deref(), "甲\n乙\n").unwrap();
        assert_eq!(repo.read(".gitignore"), expected.as_bytes());
    }
}

#[test]
fn a_file_that_is_no_editable_text_stays() {
    let repo = Repo::conflict(&["a.txt"]);
    for (contents, reason) in [
        (b"a\0b".to_vec(), "二進位"),
        (b"\xa4\xe5\n".to_vec(), "UTF-8"),
        (b"a\r\nb\n".to_vec(), "換行"),
        (vec![b'a'; MAX_TEXT_BYTES + 1], "1 MB"),
    ] {
        repo.write("a.txt", &contents);
        let seen = repo.digest("a.txt");
        repo.refused("a.txt", seen.as_deref(), "x\n", reason);
        repo.write(".gitignore", &contents);
        let error = repo.ignore(seen.as_deref(), "x\n").unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert_eq!(repo.read(".gitignore"), contents);
    }
    repo.write("a.txt", "x\n");
    let seen = repo.digest("a.txt");
    let large = "a".repeat(MAX_TEXT_BYTES + 1);
    repo.refused("a.txt", seen.as_deref(), &large, "1 MB");
    repo.refused("a.txt", seen.as_deref(), "a\0", "二進位");
}

#[test]
fn an_ignore_list_that_somebody_else_changed_stays() {
    let repo = Repo::new();
    repo.write("kept.txt", "x");
    repo.git(&["add", "kept.txt"]);
    assert_eq!(repo.ignore(None, "kept.txt\n").unwrap(), None);
    assert_eq!(repo.read(".gitignore"), b"kept.txt\n");
    assert_eq!(repo.git(&["ls-files"]), "kept.txt\n", "still tracked");

    let seen = repo.digest(".gitignore");
    repo.write(".gitignore", "other/\n");
    for old in [seen.as_deref(), None] {
        let error = repo.ignore(old, "mine/\n").unwrap_err();
        assert!(error.contains(DOCUMENT_CHANGED), "{error}");
        assert_eq!(repo.read(".gitignore"), b"other/\n");
    }
    let now = repo.digest(".gitignore");
    let copy = repo.ignore(now.as_deref(), "mine/\n").unwrap().unwrap();
    assert_eq!(fs::read(copy).unwrap(), b"other/\n");
    assert_eq!(repo.read(".gitignore"), b"mine/\n");
    let listed = repo.git(&["status", "--porcelain", "--ignored"]);
    assert!(!listed.contains("eluslot-backups"), "{listed}");

    // The same text again needs neither a write nor a copy.
    let now = repo.digest(".gitignore");
    assert_eq!(repo.ignore(now.as_deref(), "mine/\n").unwrap(), None);
    assert_eq!(fs::read_dir(repo.copies()).unwrap().count(), 1);
}

#[test]
fn without_a_copy_nothing_is_replaced() {
    let repo = Repo::conflict(&["a.txt"]);
    // A file where the folder of the copies would be.
    fs::write(repo.copies(), "x").unwrap();
    let (seen, before) = (repo.digest("a.txt"), repo.read("a.txt"));
    let error = repo
        .save("a.txt", seen.as_deref(), Some("done\n"))
        .unwrap_err();
    assert!(error.contains("無法備份"), "{error}");
    assert_eq!(repo.read("a.txt"), before);
}

#[test]
fn an_ignore_list_that_is_a_link_or_a_folder_stays() {
    let repo = Repo::new();
    fs::create_dir(repo.0.join(".gitignore")).unwrap();
    assert!(repo.ignore(None, "x\n").unwrap_err().contains("不是檔案"));
    fs::remove_dir(repo.0.join(".gitignore")).unwrap();
    let other = repo.0.join("other.txt");
    fs::write(&other, "mine\n").unwrap();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&other, repo.0.join(".gitignore"));
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&other, repo.0.join(".gitignore"));
    match linked {
        Ok(()) => {
            let seen = repo.digest("other.txt");
            let error = repo.ignore(seen.as_deref(), "x\n").unwrap_err();
            assert!(error.contains("是連結"), "{error}");
            assert_eq!(repo.read("other.txt"), b"mine\n");
        }
        // Windows asks for a right to make file links.
        Err(e) => assert_eq!(e.raw_os_error(), Some(1314), "{e}"),
    }
}

#[test]
fn a_file_is_never_taken_for_the_one_with_almost_the_same_name() {
    // The other file is not in conflict, with the same contents.
    let repo = Repo::conflict(&[" x.txt"]);
    let contents = repo.read(" x.txt");
    repo.write("x.txt", &contents);
    repo.name_refused(" x.txt", "x.txt");
    assert_eq!(repo.read(" x.txt"), contents);

    let repo = Repo::conflict(&[" x.txt", "x.txt"]);
    let contents = repo.read(" x.txt");
    repo.name_refused(" x.txt", "x.txt");
    assert_eq!(repo.read(" x.txt"), contents);
    let seen = repo.digest("x.txt");
    repo.save("x.txt", seen.as_deref(), Some("done\n")).unwrap();
    assert_eq!(repo.read(" x.txt"), contents);

    // Windows makes no such file, but the index can name it.
    // Windows also drops a dot there; elsewhere that is an ordinary name.
    let dot = cfg!(windows).then_some("x.txt.");
    for rel in ["x.txt ", "x.txt\u{3000}"].into_iter().chain(dot) {
        let repo = Repo::conflict(&["x.txt"]);
        repo.git(&["config", "core.protectNTFS", "false"]);
        let blob = repo.git(&["rev-parse", "HEAD:x.txt"]);
        let entries: String = (1..4)
            .map(|stage| format!("100644 {} {stage}\t{rel}\0", blob.trim()))
            .collect();
        repo.index(&entries);
        repo.name_refused(rel, "x.txt");
    }
}

#[test]
fn a_space_inside_a_path_belongs_to_it() {
    for rel in ["a b.txt", "src/ x.txt", "my files/x.txt"] {
        let repo = Repo::conflict(&[rel, "src/x.txt"]);
        let (seen, beside) = (repo.digest(rel), repo.read("src/x.txt"));
        let copy = repo.save(rel, seen.as_deref(), Some("done\n")).unwrap();
        assert!(PathBuf::from(copy.unwrap()).starts_with(repo.copies()));
        let write = StdGitWrite::new();
        let staged = write.conflict_save(repo.path(), rel, GitWriteApproval::granted());
        staged.unwrap();
        assert_eq!(repo.read(rel), b"done\n");
        assert_eq!(repo.read("src/x.txt"), beside);
        assert!(!repo.unmerged().contains(&format!("\t{rel}\0")));
        assert!(repo.unmerged().contains("\tsrc/x.txt\0"));
    }
}

#[test]
fn an_ignore_list_goes_into_the_named_folder_or_nowhere() {
    let repo = Repo::new();
    let named = format!("{} ", repo.path());
    let files = GitFiles {
        git: &StdGit::new(),
        fs: &StdFileSystem,
        current_root: Some(&named),
        repo: &named,
    };
    let error = files.save_ignore(None, "x\n").unwrap_err();
    assert!(error.contains("空白"), "{error}");
    assert!(!repo.0.join(".gitignore").exists());
}

#[test]
fn a_link_among_the_folders_of_the_copies_stops_the_save() {
    for link in [&[][..], &["src"], &["src", "deep"]] {
        let repo = Repo::conflict(&["src/deep/a.txt", "b.txt"]);
        let other = Repo::new();
        let mut place = repo.copies();
        place.extend(link);
        let link = place;
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        link_folder(&link, &other.0);
        let before = repo.read("src/deep/a.txt");
        let seen = repo.digest("src/deep/a.txt");
        let error = repo.save("src/deep/a.txt", seen.as_deref(), Some("done\n"));
        let error = error.unwrap_err();
        assert!(error.contains("連結"), "{error}");
        assert_eq!(repo.read("src/deep/a.txt"), before);
        let inside = fs::read_dir(&other.0).unwrap().count();
        assert_eq!(inside, 1, "only .git");
    }
}

/// Real files that cannot be written.
struct NoWrite;

impl FileSystemPort for NoWrite {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        StdFileSystem.exists(path)
    }
    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        StdFileSystem.read_to_string(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        StdFileSystem.read(path)
    }
    fn write_atomic(&self, _: &str, _: &[u8]) -> Result<(), PortError> {
        Err(PortError::Other("disk full".into()))
    }
    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        StdFileSystem.create_dir_all(path)
    }
    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        StdFileSystem.is_file(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        StdFileSystem.remove_file(path)
    }
}

#[test]
fn a_save_that_fails_leaves_no_new_folder() {
    let rel = "in/deep/a.txt";
    let repo = Repo::conflict(&[rel]);
    fs::remove_dir_all(repo.0.join("in")).unwrap();
    let files = GitFiles {
        git: &StdGit::new(),
        fs: &NoWrite,
        current_root: Some(repo.path()),
        repo: repo.path(),
    };
    let error = files.save_conflict(rel, None, Some("done\n")).unwrap_err();
    assert!(error.contains("disk full"), "{error}");
    assert!(!repo.0.join("in").exists());

    // A folder that was there before stays.
    fs::create_dir(repo.0.join("in")).unwrap();
    files.save_conflict(rel, None, Some("done\n")).unwrap_err();
    assert!(repo.0.join("in").exists() && !repo.0.join("in/deep").exists());

    assert_eq!(repo.save(rel, None, Some("done\n")).unwrap(), None);
    assert_eq!(repo.read(rel), b"done\n");
}
