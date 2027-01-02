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
    let place = git.run_index(repo, None, &["rev-parse", "--git-path", "index"], "")?;
    let place = String::from_utf8_lossy(&place).into_owned();
    let index = Path::new(repo).join(place.trim_end_matches(['\r', '\n']));
    let held = HeldIndex::take(index)?;
    let run = |args: &[&str], stdin: &str| git.run_index(repo, Some(&held.copy), args, stdin);
    let list = || Ok::<_, PortError>(stage_entries(&run(&["ls-files", "-s", "-z"], "")?));
    let blob = |version: &str| run(&["cat-file", "blob", object(version)?], "");

    let before = list()?;
    let now = before.iter().find(|entry| names(entry, rel));
    let now = now.map(|entry| entry.version.as_str());
    let wanted = || Ok::<_, PortError>(with_hunks(&blob(shown)?, patch));
    let Some(now) = now.filter(|now| *now == shown) else {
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
    let others = |all: &[StageEntry]| {
        let others = all.iter().filter(|entry| !names(entry, rel)).cloned();
        others.collect::<Vec<_>>()
    };
    let staged = after.iter().find(|entry| names(entry, rel));
    let right = match staged {
        Some(entry) => mode(&entry.version) == mode(now) && blob(&entry.version)? == wanted,
        None => false,
    };
    if !right || others(&before) != others(&after) {
        return refuse(NO_FIT);
    }
    held.put()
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
        let lock = beside(".lock");
        let file = match File::options().write(true).create_new(true).open(&lock) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return refuse(LOCKED),
            Err(e) => return refuse(&format!("無法寫入暫存區，沒有暫存（{e}）。")),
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
        match held.make_copy() {
            Ok(()) => Ok(held),
            Err(e) if e.kind() == ErrorKind::NotFound => refuse(CHANGED),
            Err(e) => refuse(&format!("無法讀取暫存區，沒有暫存（{e}）。")),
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
        done.or_else(|e| refuse(&format!("無法寫入暫存區，沒有暫存（{e}）。")))
    }

    fn write(&mut self) -> std::io::Result<()> {
        self.file.write_all(&fs::read(&self.copy)?)?;
        #[cfg(unix)]
        self.file
            .set_permissions(self.index.metadata()?.permissions())?;
        self.file.sync_all()?;
        self.file.set_modified(self.copy.metadata()?.modified()?)
    }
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
