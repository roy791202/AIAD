//! PD-GIT-PAGE-BUTTONS-01: stages one hunk over exactly the index that was shown.
//!
//! `git apply --cached` works on a copy of the index. The copy is checked, and only then takes
//! the place of the index, in the way git itself writes it: under `index.lock`. So nobody can
//! change the index between the check and the write, and a wrong result never gets there.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eluslot_ports::PortError;

use crate::git_write::HUNK_ALREADY_STAGED;
use crate::std_git::{stage_entries, StageEntry};
use crate::std_git_write::StdGitWrite;

pub(crate) const LOCKED: &str = "另一個 Git 程式正在使用這個儲存庫（index.lock），所以沒有完成。請等它結束再試；如果沒有其他 Git 程式在執行，才自行移除這個檔案。";
const CHANGED: &str = "暫存區在顯示之後已變更，沒有暫存；請看過新的差異再試（patch drift）。";
const READ_ONLY: &str = "暫存區檔案（index）是唯讀的，所以沒有變更；請取消它的唯讀屬性再試。";
const NO_FIT: &str = "這個區塊和顯示的位置或內容不符，沒有暫存；請重新整理再試（patch drift）。";

fn refuse<T>(reason: &str) -> Result<T, PortError> {
    Err(PortError::Git(reason.into()))
}

/// `shown` has the mode and the blob of `rel` in the index that `patch` was made from.
/// The patch is for `rel` and not for any other file.
pub(crate) fn stage(
    git: &StdGitWrite,
    repo: &str,
    rel: &str,
    patch: &str,
    shown: &str,
) -> Result<(), PortError> {
    let held = HeldIndex::take(index_of(git, repo)?)?;
    let run = |args: &[&str], stdin: &str| git.run_index(repo, Some(&held.copy), args, stdin);
    let list = || Ok::<_, PortError>(stage_entries(&run(&["ls-files", "-s", "-z"], "")?));
    let blob = |version: &str| run(&["cat-file", "blob", object(version)?], "");

    // `skip-worktree` and `assume-unchanged`; such a file has no diff that could be shown.
    let tags = run(&["ls-files", "-v", "-z"], "")?;
    let before = list()?;
    let now = before.iter().find(|entry| names(entry, rel));
    let now = now.map(|entry| entry.version.as_str());
    let wanted = || Ok::<_, PortError>(with_hunks(&blob(shown)?, patch));
    let plain = [b"H ", rel.as_bytes()].concat();
    let plain = tags.split(|byte| *byte == 0).any(|entry| entry == plain);
    let Some(now) = now.filter(|now| *now == shown && plain) else {
        let already = now.is_some_and(|now| {
            let same_mode = mode(now) == mode(shown);
            let whole = run(&["hash-object", "--", rel], "");
            let whole = whole
                .is_ok_and(|id| String::from_utf8_lossy(&id).trim() == object(now).unwrap_or(""));
            let hunk =
                || matches!((blob(now), wanted()), (Ok(now), Ok(Some(wanted))) if now == wanted);
            same_mode && (whole || hunk())
        });
        return refuse(if already {
            HUNK_ALREADY_STAGED
        } else {
            CHANGED
        });
    };
    let Some(wanted) = wanted()? else {
        return refuse(NO_FIT);
    };
    let apply = [
        "-c",
        "apply.ignoreWhitespace=no",
        "apply",
        "--cached",
        "--whitespace=nowarn",
        "-",
    ];
    if run(&apply, patch).is_err() {
        return refuse(NO_FIT);
    }
    // Git looks for the lines at other places too. The index has to hold what was shown.
    let after = list()?;
    let staged = after.iter().find(|entry| names(entry, rel));
    let Some(staged) = staged.map(|entry| entry.version.as_str()) else {
        return refuse(NO_FIT);
    };
    let right = is_as_shown((now, &wanted), (staged, &blob(staged)?));
    if !right || others(&before, &[rel]) != others(&after, &[rel]) {
        return refuse(NO_FIT);
    }
    held.put()
}

/// Mode and text of the entry that was shown with the hunk in it, and of the staged one.
fn is_as_shown(wanted: (&str, &[u8]), staged: (&str, &[u8])) -> bool {
    mode(wanted.0) == mode(staged.0) && wanted.1 == staged.1
}

fn others<'a>(all: &'a [StageEntry], but: &[&str]) -> Vec<&'a StageEntry> {
    let others = all.iter();
    others
        .filter(|entry| !but.iter().any(|rel| names(entry, rel)))
        .collect()
}

/// Gives both names of a renamed file what HEAD has for them, `added` first. One of them is a
/// folder of the other, so a single `git reset` cannot name both and nothing else.
pub(crate) fn unstage_nested_rename(
    git: &StdGitWrite,
    repo: &str,
    added: &str,
    removed: &str,
) -> Result<(), PortError> {
    let held = HeldIndex::take(index_of(git, repo)?)?;
    let run = |args: &[&str]| git.run_index(repo, Some(&held.copy), args, "");
    let list = || Ok::<_, PortError>(stage_entries(&run(&["ls-files", "-s", "-z"])?));
    let before = list()?;
    for rel in [added, removed] {
        run(&reset_only(&[rel])
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>())?;
    }
    if others(&before, &[added, removed]) != others(&list()?, &[added, removed]) {
        return refuse(CHANGED);
    }
    held.put()
}

/// `git reset` of exactly these files: a name alone would also mean a folder of that name.
pub(crate) fn reset_only(files: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = ["--no-literal-pathspecs", "reset", "--"]
        .map(Into::into)
        .into();
    args.extend(files.iter().map(|rel| format!(":(literal){rel}")));
    args.extend(files.iter().map(|rel| format!(":(exclude,literal){rel}/")));
    args
}

fn index_of(git: &StdGitWrite, repo: &str) -> Result<PathBuf, PortError> {
    let place = git.run_index(repo, None, &["rev-parse", "--git-path", "index"], "")?;
    let place = String::from_utf8_lossy(&place).into_owned();
    Ok(Path::new(repo).join(place.trim_end_matches(['\r', '\n'])))
}

fn names(entry: &StageEntry, rel: &str) -> bool {
    entry.stage == "0" && entry.path == rel.as_bytes()
}

fn mode(version: &str) -> &str {
    version.split(' ').next().unwrap_or("")
}

fn object(version: &str) -> Result<&str, PortError> {
    let id = version.split(' ').nth(1).unwrap_or("");
    if id.len() < 40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return refuse(CHANGED);
    }
    Ok(id)
}

/// `text` with the hunks of `patch`, each exactly at the line it names. `None` when one does
/// not fit there.
fn with_hunks(text: &[u8], patch: &str) -> Option<Vec<u8>> {
    let lines: Vec<&[u8]> = text.split_inclusive(|byte| *byte == b'\n').collect();
    let mut out: Vec<&[u8]> = Vec::new();
    let mut at = 0;
    let mut rest = patch.split_inclusive('\n').peekable();
    while let Some(header) = rest.next() {
        if !header.starts_with("@@ ") {
            continue;
        }
        let (start, mut old, mut new) = ranges(header)?;
        // Without old lines the number is that of the line before.
        let start = if old == 0 {
            start
        } else {
            start.checked_sub(1)?
        };
        out.extend(lines.get(at..start)?);
        at = start;
        while old + new > 0 {
            let line = rest.next()?;
            let (kind, mut body) = match line.as_bytes() {
                // Without its space with `diff.suppressBlankEmpty`.
                b"\n" => (b' ', line.as_bytes()),
                [kind, body @ ..] => (*kind, body),
                [] => return None,
            };
            if rest.peek().is_some_and(|next| next.starts_with('\\')) {
                body = body.strip_suffix(b"\n")?;
                rest.next();
            }
            if kind != b'+' {
                old = old.checked_sub(1)?;
                if lines.get(at) != Some(&body) {
                    return None;
                }
                at += 1;
            }
            if kind != b'-' {
                new = new.checked_sub(1)?;
                out.push(body);
            }
        }
    }
    out.extend(lines.get(at..)?);
    Some(out.concat())
}

/// The first old line, and how many old and new lines there are.
fn ranges(header: &str) -> Option<(usize, usize, usize)> {
    let mut parts = header.split(' ').skip(1);
    let range = |part: &str, sign| {
        let part = part.strip_prefix(sign)?;
        let (start, count) = part.split_once(',').unwrap_or((part, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    let (start, old) = range(parts.next()?, '-')?;
    let (_, new): (usize, usize) = range(parts.next()?, '+')?;
    Some((start, old, new))
}

/// The index, locked against other programs, with a copy to change.
struct HeldIndex {
    index: PathBuf,
    lock: PathBuf,
    file: File,
    copy: PathBuf,
    placed: bool,
}

impl HeldIndex {
    fn take(index: PathBuf) -> Result<Self, PortError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let beside = |end: &str| {
            let mut name = index.clone().into_os_string();
            name.push(end);
            PathBuf::from(name)
        };
        // Git on Unix replaces such an index all the same; on Windows it depends on its version.
        if index
            .metadata()
            .is_ok_and(|found| found.permissions().readonly())
        {
            return refuse(READ_ONLY);
        }
        let lock = beside(".lock");
        let file = match File::options().write(true).create_new(true).open(&lock) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return refuse(LOCKED),
            Err(e) => return refuse(&format!("無法寫入暫存區，沒有變更（{e}）。")),
        };
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let copy = beside(&format!(".eluslot-{}-{number}", std::process::id()));
        // From here on both files go with `held`.
        let held = Self {
            index,
            lock,
            file,
            copy,
            placed: false,
        };
        held.remove_leftovers();
        match held.make_copy() {
            Ok(()) => Ok(held),
            Err(e) if e.kind() == ErrorKind::NotFound => refuse(CHANGED),
            Err(e) => refuse(&format!("無法讀取暫存區，沒有變更（{e}）。")),
        }
    }

    /// Copies of an App that was ended in the middle. Whoever works on one holds the lock,
    /// and that is this one now.
    fn remove_leftovers(&self) {
        let Some((folder, index)) = self.index.parent().zip(self.index.file_name()) else {
            return;
        };
        let index = index.to_string_lossy();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let ours = name.to_str().and_then(|name| name.strip_prefix(&*index));
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            if is_file && ours.is_some_and(is_copy) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// With the time of the index: git compares it with the times of the files.
    fn make_copy(&self) -> std::io::Result<()> {
        let time = self.index.metadata()?.modified()?;
        fs::copy(&self.index, &self.copy)?;
        File::options()
            .write(true)
            .open(&self.copy)?
            .set_modified(time)
    }

    fn put(mut self) -> Result<(), PortError> {
        self.place()
    }

    fn place(&mut self) -> Result<(), PortError> {
        let done = self.write().and_then(|()| {
            // Windows refuses for a moment while another program reads the index.
            let mut tries = 0;
            loop {
                match fs::rename(&self.lock, &self.index) {
                    Err(e) if e.kind() == ErrorKind::PermissionDenied && tries < 20 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    done => return done,
                }
            }
        });
        self.placed = done.is_ok();
        done.or_else(|e| refuse(&format!("無法寫入暫存區，沒有變更（{e}）。")))
    }

    fn write(&mut self) -> std::io::Result<()> {
        self.file.write_all(&fs::read(&self.copy)?)?;
        #[cfg(unix)]
        self.file
            .set_permissions(self.index.metadata()?.permissions())?;
        self.file.sync_all()
    }
}

/// What follows the name of the index in that of a copy: `.eluslot-<process>-<number>`, and
/// `.lock` after it while git writes the copy.
fn is_copy(rest: &str) -> bool {
    let rest = rest.strip_suffix(".lock").unwrap_or(rest);
    let numbers = rest
        .strip_prefix(".eluslot-")
        .and_then(|rest| rest.split_once('-'));
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    numbers.is_some_and(|(process, count)| number(process) && number(count))
}

impl Drop for HeldIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.copy);
        // Once it is the index, a lock there is somebody else's.
        if !self.placed {
            let _ = fs::remove_file(&self.lock);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// With a file `index` in it.
    fn folder(name: &str) -> Folder {
        let name = format!("eluslot-held-index-{name}-{}", std::process::id());
        let folder = Folder(std::env::temp_dir().join(name));
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("index"), "first").unwrap();
        folder
    }

    #[test]
    fn a_hunk_fits_only_at_the_line_it_names() {
        let text = "same\nold\nsame\nold\nsame\n";
        let patch = |start| format!("@@ -{start} +{start} @@\n-old\n+new\n");
        let at = |start| with_hunks(text.as_bytes(), &patch(start));
        assert_eq!(at(2).unwrap(), b"same\nnew\nsame\nold\nsame\n");
        assert_eq!(at(4).unwrap(), b"same\nold\nsame\nnew\nsame\n");
        for start in [0, 1, 3, 5, 6, 9] {
            assert!(at(start).is_none(), "{start}");
        }
    }

    #[test]
    fn mode_and_text_have_to_be_those_that_were_shown() {
        let (plain, program) = ("100644 1", "100755 2");
        assert!(is_as_shown((plain, b"a"), ("100644 2", b"a")));
        assert!(!is_as_shown((plain, b"a"), (program, b"a")));
        assert!(!is_as_shown((plain, b"a"), (plain, b"b")));
    }

    #[test]
    fn a_lock_after_the_index_is_placed_is_not_ours() {
        let folder = folder("placed");
        let index = folder.0.join("index");
        let mut held = HeldIndex::take(index.clone()).unwrap();
        fs::write(&held.copy, "second").unwrap();
        held.place().unwrap();
        assert!(!held.lock.exists());
        fs::write(&held.lock, "theirs").unwrap();
        let (lock, copy) = (held.lock.clone(), held.copy.clone());
        drop(held);
        assert_eq!(fs::read(lock).unwrap(), b"theirs");
        assert!(!copy.exists());
        assert_eq!(fs::read(index).unwrap(), b"second");
        // Not placed: the lock is ours and goes.
        let index = folder.0.join("other");
        fs::write(&index, "first").unwrap();
        let held = HeldIndex::take(index).unwrap();
        let lock = held.lock.clone();
        assert!(lock.exists());
        drop(held);
        assert!(!lock.exists());
    }

    /// Windows lets nobody replace a file that another program reads without sharing it.
    #[cfg(windows)]
    #[test]
    fn an_index_that_is_read_for_a_moment_is_replaced_after_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = folder("read");
        let index = folder.0.join("index");
        let held = HeldIndex::take(index.clone()).unwrap();
        fs::write(&held.copy, "second").unwrap();
        // FILE_SHARE_READ
        let reader = File::options()
            .read(true)
            .share_mode(1)
            .open(&index)
            .unwrap();
        let reading = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(reader);
        });
        held.put().unwrap();
        reading.join().unwrap();
        assert_eq!(fs::read(index).unwrap(), b"second");
    }

    #[test]
    fn copies_that_were_left_go_and_other_files_stay() {
        let folder = folder("left");
        let left = ["index.eluslot-12-0", "index.eluslot-12-3.lock"];
        let others = [
            "index.eluslot",
            "index.eluslot-",
            "index.eluslot-12",
            "index.eluslot-12-",
            "index.eluslot--1",
            "index.eluslot-12-0.bak",
            "index.eluslot-a-0",
            "index.eluslot-12-0-1",
            "my-index.eluslot-12-0",
            "other.eluslot-12-0",
            "index.backup",
            "sharedindex.12",
        ];
        for name in left.iter().chain(&others) {
            fs::write(folder.0.join(name), "").unwrap();
        }
        fs::create_dir(folder.0.join("index.eluslot-12-9")).unwrap();
        // While another program holds the lock, a copy can be in use.
        let lock = folder.0.join("index.lock");
        fs::write(&lock, "").unwrap();
        assert!(HeldIndex::take(folder.0.join("index")).is_err());
        assert!(left.iter().all(|name| folder.0.join(name).exists()));
        fs::remove_file(lock).unwrap();
        drop(HeldIndex::take(folder.0.join("index")).unwrap());
        assert!(!left.iter().any(|name| folder.0.join(name).exists()));
        assert!(others.iter().all(|name| folder.0.join(name).exists()));
        assert!(folder.0.join("index.eluslot-12-9").exists());
    }

    #[test]
    fn a_read_only_index_is_named() {
        let folder = folder("read-only");
        let index = folder.0.join("index");
        let plain = index.metadata().unwrap().permissions();
        let mut read_only = plain.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&index, read_only).unwrap();
        let error = HeldIndex::take(index.clone()).err().unwrap().to_string();
        fs::set_permissions(&index, plain).unwrap();
        assert!(error.contains("唯讀"), "{error}");
        assert!(!folder.0.join("index.lock").exists());
    }
}
