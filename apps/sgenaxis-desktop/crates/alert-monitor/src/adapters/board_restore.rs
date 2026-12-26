//! `alert-monitor board restore` (PD-ALERT-BOARD-RESTORE-01, 03 §3.4): the Owner puts the
//! board back to the last commit, so that git can update it. Only what the monitor
//! wrote may go; whatever cannot be told apart counts as somebody's work.
//!
//! Whether a card holds only marks is found by writing the marks of `marks.json` onto
//! the card of the last commit once more, the way `boardjson.rs` does: whatever then
//! still differs is not the monitor's.
//!
//! It can be ended at any step and started again: `marks.json` is finished before the
//! board changes, and the board changes in one step.
use crate::adapters::boardjson::{fix_card, BoardJsonFile, MONITOR};
use crate::adapters::config::replace_file;
use crate::adapters::git_guard::{Git, BOARD};
use crate::adapters::instance_lock::LockError;
use crate::adapters::marks::{Mark, Memory};
use crate::adapters::runner::{
    exit_code, message, project_folder, Files, Outside, BUSY, DONE, FAILED, UNFIT, UNUSABLE,
};
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{BoardReadPort, ClockPort, FixCardSpec, FixNote, PortError};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const CHANGED: &str = "docs/board.json or the last commit changed meanwhile. The board was not \
     put back. Close programs that use it and try again";
const LOCKED: &str = "git's index.lock is there: a git command is at work in this folder, or one \
     was ended before it was done. The board was not put back. Make sure that no git is running \
     here, also none of an editor. If index.lock is still there then, delete it, and try again";

const CLOSE_FIRST: &str = "Close programs that are editing docs/board.json first, and do not \
     use git in this folder meanwhile: what happens at the very moment of the change is not \
     noticed, and what is saved then would be lost.";

/// Why nothing was put back.
struct Refusal {
    code: u8,
    why: String,
}

fn refuse(code: u8, why: impl Into<String>) -> Refusal {
    Refusal {
        code,
        why: why.into(),
    }
}

impl From<PortError> for Refusal {
    fn from(e: PortError) -> Self {
        refuse(exit_code(&e), message(&e))
    }
}

/// `args` is what follows `board`.
pub(super) fn run<O: Outside>(
    args: &[OsString],
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let (root, dry_run) = match parse(args) {
        Ok(parsed) => parsed,
        Err(why) => {
            let _ = writeln!(err, "alert-monitor: {why}. See alert-monitor --help.");
            return UNUSABLE;
        }
    };
    // Card ids come from the board: no control characters may reach a terminal.
    let mut say = |line: &str| {
        let _ = writeln!(out, "{}", line.escape_debug());
    };
    match restore(&Files::under(&root), dry_run, outside, &mut say) {
        Ok(()) => DONE,
        Err(Refusal { code, why }) => {
            let _ = writeln!(err, "alert-monitor: {}", why.escape_debug());
            code
        }
    }
}

/// Errors never repeat what was typed.
fn parse(args: &[OsString]) -> Result<(PathBuf, bool), &'static str> {
    let mut args = args.iter();
    if args.next().map_or(true, |a| a != "restore") {
        return Err("the only board command is board restore");
    }
    let (mut root, mut dry_run) = (None, false);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--root") if root.is_some() => return Err("--root is given more than once"),
            Some("--root") => root = Some(args.next().ok_or("--root needs a folder")?.into()),
            Some("--dry-run") if !dry_run => dry_run = true,
            _ => return Err("only --root <folder> and one --dry-run can follow board restore"),
        }
    }
    Ok((project_folder(root)?, dry_run))
}

fn restore<O: Outside>(
    files: &Files,
    dry_run: bool,
    outside: &O,
    say: &mut dyn FnMut(&str),
) -> Result<(), Refusal> {
    // A dry run makes no file. As long as there is none, nobody can hold it.
    let _lock = if dry_run && !files.lock.exists() {
        None
    } else {
        Some(outside.lock(&files.lock).map_err(|e| match e {
            LockError::Busy => refuse(
                BUSY,
                "another run is still working on this project. Nothing was done",
            ),
            LockError::Failed(ErrorKind::NotFound) => refuse(
                UNUSABLE,
                "the monitor has no folder in this project, so it cannot have marked the board",
            ),
            LockError::Failed(kind) => refuse(
                FAILED,
                format!("monitor.lock cannot be opened: {kind:?}. Nothing was done"),
            ),
        })?)
    };
    let mut memory = Memory::load(&files.marks)?;
    let head = last_commit(&outside.git(&files.root), &files.root)?;
    if head.is_board_staged {
        return Err(refuse(
            UNUSABLE,
            "docs/board.json has staged changes. Nothing was changed. Unstage or commit them \
             yourself first",
        ));
    }
    let bytes = fs::read(&files.board).map_err(|e| match e.kind() {
        ErrorKind::NotFound => refuse(
            UNUSABLE,
            "docs/board.json is missing. The monitor never deletes it, so nothing was done",
        ),
        kind => refuse(FAILED, format!("docs/board.json cannot be read: {kind:?}")),
    })?;
    let not_json = "docs/board.json is not valid JSON, so it cannot be told what is the \
         monitor's. Nothing was changed. Put that right yourself first";
    let text = std::str::from_utf8(&bytes).map_err(|_| refuse(UNUSABLE, not_json))?;
    let board = read_json(text).ok_or_else(|| refuse(UNUSABLE, not_json))?;
    let (content, is_certain) = as_checked_out(&head, text);
    if text == content {
        say("Nothing to put back: docs/board.json is the one of the last commit.");
        return Ok(());
    }
    let committed = read_json(&head.board).ok_or_else(|| {
        refuse(
            FAILED,
            "docs/board.json in the last commit is not valid JSON, so nothing can be compared",
        )
    })?;

    // As in a tick, an interrupted write is finished first; saved only once it is clear
    // that the board will be put back.
    let settled = memory.recovered(&files.board)?;
    let mut found = compare(&committed, &board, settled.written(), &settled.fix_cards());
    let is_state = |field: &String| field == MONITOR;
    if found.others.iter().any(is_state) && settled.has_shown(board.get(MONITOR)) {
        found.others.retain(|field| !is_state(field));
        let what = "the state of the monitor: how its last checks went";
        found.marks.push(what.into());
    }
    let would = if dry_run { "would be" } else { "are to be" };
    if !found.marks.is_empty() {
        say(&format!("Marks of the monitor that {would} removed:"));
        found.marks.iter().for_each(|m| say(&format!("  {m}")));
    }
    if !found.others.is_empty() {
        say("Changes that are not the monitor's:");
        found.others.iter().for_each(|o| say(&format!("  {o}")));
        return Err(refuse(
            UNUSABLE,
            "docs/board.json has changes that are not the monitor's, see above. Nothing was \
             changed. Commit them to another branch or undo them yourself, then try again",
        ));
    }
    if found.marks.is_empty() {
        say("Only the layout differs from the last commit, not the contents.");
    }
    say(CLOSE_FIRST);
    if dry_run {
        say("Dry run: nothing was changed.");
        return Ok(());
    }

    memory.recover(&files.board)?;
    let backup = back_up(files, text, &*outside.clock())?;
    say(&format!("Backup of the board: {}", backup.display()));
    // Reading the cards removes what an interrupted write of the board left behind.
    let _ = BoardJsonFile::new(&files.board, outside.clock()).cards();
    let is_unchanged = || {
        let is_same = || fs::read(&files.board).is_ok_and(|now| now == bytes);
        let now = last_commit(&outside.git(&files.root), &files.root).map_err(|_| CHANGED)?;
        if now.id != head.id || now.is_board_staged || !is_same() {
            return Err(CHANGED);
        }
        is_still(&now, &outside.git(&files.root))?;
        is_same().then_some(()).ok_or(CHANGED)
    };
    // The next check puts them back.
    memory.take_off(found.fix_cards)?;
    let put = put_in_place(&files.board, &content, is_unchanged);
    if put.is_err() {
        // They are still there. If this fails, the next run finds that out.
        let _ = memory.recover(&files.board);
    }
    put?;
    if is_certain {
        say("docs/board.json is the one of the last commit again.");
    } else {
        say(
            "docs/board.json has the contents of the last commit again. Git did not note which \
             line ends it wrote there, so they were kept. If git status still shows the board \
             as changed, first run git diff --ignore-cr-at-eol docs/board.json. If that shows \
             any change, somebody made it since: stop there, because it is not in the backup \
             and would be lost. Only if it shows none, run git restore docs/board.json.",
        );
    }
    say(
        "Next: run git pull --ff-only in the project folder. The next check sets the lights again.",
    );
    Ok(())
}

// ---- git ----

struct LastCommit {
    id: String,
    /// Its board, as stored in git.
    board: String,
    /// Size of the board file when git last found it unchanged, if that is known.
    size: Option<usize>,
    is_board_staged: bool,
    index_file: PathBuf,
    /// Read before the staged changes, so that it tells of every later one.
    index: Option<Vec<u8>>,
}

/// Whether nothing was staged or committed since `then`, as quickly as that can be told:
/// one call of git, then its index. `git add` and `git commit` hold a lock on that until
/// they are done. What starts after this is not seen.
fn is_still(then: &LastCommit, git: &Git) -> Result<(), &'static str> {
    let head = git.run(&["rev-parse", "--verify", "-q", "HEAD^{commit}"]);
    if !head.is_ok_and(|now| now.code == Some(0) && now.out.trim() == then.id) {
        return Err(CHANGED);
    }
    match fs::symlink_metadata(then.index_file.with_file_name("index.lock")) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        _ => return Err(LOCKED),
    }
    let is_same = fs::read(&then.index_file).ok() == then.index;
    is_same.then_some(()).ok_or(CHANGED)
}

/// Which branch is checked out does not matter, only that nothing is half done.
fn last_commit(git: &Git, root: &Path) -> Result<LastCommit, Refusal> {
    let no_answer = || {
        refuse(
            FAILED,
            "git could not tell the state of the project folder. Nothing was changed. Run git \
             status there to see why",
        )
    };
    let ask = |args: &[&str]| git.run(args).map_err(|_| no_answer());
    let real = |p: &Path| fs::canonicalize(p).ok();

    let top = ask(&["rev-parse", "--show-toplevel"])?;
    let folder = real(Path::new(top.out.trim_end_matches(['\r', '\n'])));
    if top.code != Some(0) || folder.is_none() || folder != real(root) {
        return Err(refuse(
            UNFIT,
            "the project folder is not the top of a git working folder that git trusts. Run git \
             status there",
        ));
    }
    // Files that exist while something is unfinished.
    const UNFINISHED: [(&str, &str); 6] = [
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("sequencer", "cherry-pick or revert of several commits"),
    ];
    let mut args = vec!["rev-parse"];
    for (file, _) in UNFINISHED {
        args.extend(["--git-path", file]);
    }
    let paths = ask(&args)?;
    if paths.code != Some(0) || paths.out.lines().count() != UNFINISHED.len() {
        return Err(no_answer());
    }
    for (path, (_, what)) in paths.out.lines().zip(UNFINISHED) {
        if root.join(path).exists() {
            return Err(refuse(
                UNFIT,
                format!("a {what} is not finished. Nothing was changed. Finish or undo it first"),
            ));
        }
    }

    let id = ask(&["rev-parse", "--verify", "-q", "HEAD^{commit}"])?;
    if id.code != Some(0) {
        return Err(no_answer());
    }
    let id = id.out.trim().to_string();
    let object = format!("{id}:{BOARD}");
    let size = ask(&["cat-file", "-s", &object])?;
    let board = ask(&["cat-file", "blob", &object])?;
    if size.code != Some(0) || board.code != Some(0) {
        return Err(refuse(
            FAILED,
            "docs/board.json cannot be read from the last commit. Nothing was changed",
        ));
    }
    // Text that is not UTF-8 arrives changed.
    if size.out.trim().parse() != Ok(board.out.len()) {
        return Err(no_answer());
    }
    let index_file = ask(&["rev-parse", "--git-path", "index"])?;
    let index_file = root.join(index_file.out.trim_end_matches(['\r', '\n']));
    let index = fs::read(&index_file).ok();
    let staged = ask(&["diff", "--cached", "--quiet", "--", BOARD])?;
    let blob = ask(&["rev-parse", "--verify", "-q", &object])?;
    let size = index
        .as_ref()
        .and_then(|index| size_in_index(index, blob.out.trim()));
    Ok(LastCommit {
        id,
        board: board.out,
        size,
        is_board_staged: match staged.code {
            Some(0) => false,
            Some(1) => true,
            _ => return Err(no_answer()),
        },
        index_file,
        index,
    })
}

/// The size of the board file in the index, where an entry has the size (4 bytes), the
/// id of the content, 2 bytes with flags and the length of the name, and the name.
fn size_in_index(index: &[u8], blob: &str) -> Option<usize> {
    let id: Vec<u8> = (0..blob.len() / 2)
        .map(|n| u8::from_str_radix(blob.get(2 * n..2 * n + 2)?, 16).ok())
        .collect::<Option<_>>()?;
    if id.is_empty() {
        return None;
    }
    index.windows(4 + id.len() + 2).find_map(|entry| {
        let (size, rest) = entry.split_at(4);
        let flags = u16::from_be_bytes(rest[id.len()..].try_into().ok()?);
        let is_board = rest.starts_with(&id) && usize::from(flags & 0x0fff) == BOARD.len();
        let size = u32::from_be_bytes(size.try_into().ok()?);
        is_board.then_some(size as usize)
    })
}

/// The board as git writes it to the folder: with LF, or with CRLF in the whole file.
/// None of the git commands the monitor may use tells the settings for that, but the
/// size git noted does, and only a file of that size counts as unchanged. If it tells
/// nothing, the board that is there does: the monitor keeps its line ends.
///
/// Also whether git then counts the board as unchanged: it must have the size git noted.
/// Of size 0 git compares the content, for which LF is right with any setting. Without a
/// size, no command the monitor may use tells. Known limit: nor is it noticed if the
/// settings were changed after git noted the size.
fn as_checked_out(head: &LastCommit, here: &str) -> (String, bool) {
    let lf = &head.board;
    let crlf = lf.replace('\n', "\r\n");
    let is_crlf = match head.size {
        _ if lf.contains('\r') => false,
        Some(size) if size == crlf.len() => true,
        Some(size) if size == lf.len() => false,
        _ => here.contains("\r\n"),
    };
    let content = if is_crlf { crlf } else { lf.clone() };
    let is_certain = head.size == Some(content.len()) || head.size == Some(0) && !is_crlf;
    (content, is_certain)
}

// ---- whose changes ----

fn read_json(text: &str) -> Option<Value> {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Lines to show, by who made the change.
#[derive(Default)]
struct Comparison {
    marks: Vec<String>,
    others: Vec<String>,
    /// FIX cards that only the monitor wrote, as they are now.
    fix_cards: Vec<FixCardSpec>,
}

fn compare(
    committed: &Value,
    board: &Value,
    written: &[Mark],
    opened: &[FixCardSpec],
) -> Comparison {
    let mut found = Comparison::default();
    let cards = |v: &Value| v["items"].as_array().cloned();
    let (Some(old), Some(new)) = (cards(committed), cards(board)) else {
        found.others = differing(committed, board, "docs/board.json");
        return found;
    };
    let fields = differing(committed, board, "docs/board.json");
    found.others = fields.into_iter().filter(|f| f != "items").collect();

    let ids = |cards: &[Value]| cards.iter().map(|c| c["id"].clone()).collect::<Vec<_>>();
    let mut left: Vec<&Value> = old.iter().collect();
    let mut is_same_set = true;
    // Without the FIX cards of the monitor.
    let mut kept = Vec::new();
    for card in &new {
        let name = name_of(card);
        let Some(at) = left.iter().position(|c| c["id"] == card["id"]) else {
            let is_first = !found.fix_cards.iter().any(|f| f.id() == name);
            if let Some(fix) = opened.iter().find(|f| f.id() == name && is_first) {
                let (expected, marks) = with_marks(&fix_card(fix), card, written);
                found.marks.push(format!("{name}: opened by the monitor"));
                found.marks.extend(marks.iter().map(|m| describe(m)));
                let fields = differing(&expected, card, "not an object");
                let others = fields.iter().map(|f| format!("{name}: {f}"));
                found.others.extend(others);
                found.fix_cards.push(as_it_is(fix, card));
                continue;
            }
            found.others.push(format!("{name}: added"));
            is_same_set = false;
            continue;
        };
        kept.push(card.clone());
        let before = left.remove(at);
        if before == card {
            continue;
        }
        let (expected, marks) = with_marks(before, card, written);
        found.marks.extend(marks.iter().map(|m| describe(m)));
        let fields = differing(&expected, card, "not an object");
        found
            .others
            .extend(fields.iter().map(|f| format!("{name}: {f}")));
    }
    for card in &left {
        found.others.push(format!("{}: removed", name_of(card)));
    }
    if is_same_set && left.is_empty() && ids(&old) != ids(&kept) {
        found.others.push("the order of the cards".into());
    }
    found
}

/// With the notes the card has got since.
fn as_it_is(fix: &FixCardSpec, card: &Value) -> FixCardSpec {
    let text = |v: &Value| v.as_str().map(String::from);
    let notes = entries(card, "notes").iter().map(|n| FixNote {
        at: text(&n["at"]),
        text: text(&n["text"]).unwrap_or_default(),
    });
    FixCardSpec {
        notes: notes.collect(),
        ..fix.clone()
    }
}

fn name_of(card: &Value) -> &str {
    card["id"].as_str().unwrap_or("a card without id")
}

/// Fields that are not the same; `whole` if these are not two objects.
fn differing(a: &Value, b: &Value, whole: &str) -> Vec<String> {
    match (a.as_object(), b.as_object()) {
        (Some(x), Some(y)) => {
            let missing = y.keys().filter(|k| !x.contains_key(*k));
            x.keys()
                .chain(missing)
                .filter(|k| x.get(*k) != y.get(*k))
                .cloned()
                .collect()
        }
        _ if a == b => Vec::new(),
        _ => vec![whole.into()],
    }
}

fn entries<'a>(card: &'a Value, key: &str) -> &'a [Value] {
    card[key].as_array().map_or(&[], Vec::as_slice)
}

/// The committed card with the marks that `card` got since then.
fn with_marks<'a>(before: &Value, card: &Value, written: &'a [Mark]) -> (Value, Vec<&'a Mark>) {
    let has_entry = |key: &str, at: &str| {
        let new = entries(card, key).iter().skip(entries(before, key).len());
        new.into_iter()
            .any(|e| e["by"] == "monitor" && e["at"] == at)
    };
    let is_here = |m: &Mark| has_entry("history", &m.at) || has_entry("notes", &m.at);
    let mut expected = before.clone();
    let mut marks: Vec<&Mark> = Vec::new();
    if !before.is_object() {
        return (expected, marks);
    }
    for mark in written {
        // Made again within the same second after the board was put back: once here.
        if card["id"] == mark.card_id && is_here(mark) && !marks.contains(&mark) {
            write_mark(&mut expected, mark);
            marks.push(mark);
        }
    }
    (expected, marks)
}

/// What `BoardJsonFile` does with this mark. What was there before is taken from the
/// card and not from the mark: a person may have changed that.
fn write_mark(card: &mut Value, mark: &Mark) {
    let from = card["light"].as_str().unwrap_or_default().to_string();
    let mut to = from.clone();
    let mut progress = None;
    if let Some((light, reason)) = &mark.light {
        if *light != from {
            progress = Some(progress_at(card)).filter(|p| parse_rfc3339(p).is_some());
            card["updatedAt"] = json!(mark.at);
        }
        to.clone_from(light);
        card["light"] = json!(light);
        card["lightReason"] = json!(reason);
    }
    for text in &mark.notes {
        let note = json!({ "at": mark.at, "by": "monitor", "text": text });
        push(card, "notes", note);
    }
    for text in &mark.history {
        let note = match &progress {
            Some(p) => format!("{text}; progress-at={p}"),
            None => text.clone(),
        };
        let entry = json!({
            "at": mark.at, "from": from, "to": to, "by": "monitor", "note": note
        });
        push(card, "history", entry);
    }
}

fn push(card: &mut Value, key: &str, entry: Value) {
    match card[key].as_array_mut() {
        Some(list) => list.push(entry),
        None => card[key] = json!([entry]),
    }
}

/// When the card last made real progress, as `boardjson.rs` reads it.
fn progress_at(card: &Value) -> String {
    let updated = card["updatedAt"].as_str().unwrap_or_default();
    entries(card, "history")
        .last()
        .filter(|h| h["by"] == "monitor" && h["at"] == updated)
        .and_then(|h| h["note"].as_str()?.rsplit_once("; progress-at="))
        .map(|(_, time)| time)
        .filter(|time| parse_rfc3339(time).is_some())
        .unwrap_or(updated)
        .into()
}

fn describe(mark: &Mark) -> String {
    let light = match &mark.light {
        Some((light, reason)) => format!("light {} -> {light} ({reason}), ", mark.from),
        None => String::new(),
    };
    format!(
        "{}: {light}{} in notes, {} in history, of {}",
        mark.card_id,
        mark.notes.len(),
        mark.history.len(),
        mark.at
    )
}

// ---- files ----

/// Keep the board as it is now in a file of its own, named by the time.
fn back_up(files: &Files, text: &str, clock: &dyn ClockPort) -> Result<PathBuf, Refusal> {
    let folder = files.marks.with_file_name("backups");
    let time = clock
        .now_rfc3339()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let failed = |e: std::io::Error| {
        refuse(
            FAILED,
            format!(
                "the backup of the board cannot be written: {:?}. The board was not changed",
                e.kind()
            ),
        )
    };
    fs::create_dir_all(&folder).map_err(failed)?;
    let free = (1..)
        .map(|n| match n {
            1 => folder.join(format!("board-{time}.json")),
            n => folder.join(format!("board-{time}-{n}.json")),
        })
        .find(|path| fs::symlink_metadata(path).is_err());
    let path = free.unwrap_or_default();
    replace_file(&path, text).map_err(failed)?;
    Ok(path)
}

/// Replace the board in one step, like `replace_atomically` in `boardjson.rs`. Its last
/// look is `is_unchanged`; a change between that and the rename is lost, and what git does
/// in that moment is not noticed.
fn put_in_place(
    board: &Path,
    content: &str,
    is_unchanged: impl FnOnce() -> Result<(), &'static str>,
) -> Result<(), Refusal> {
    let mut name = board.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".monitor-{}.tmp", std::process::id()));
    let new = board.with_file_name(name);
    let failed = |e: std::io::Error| {
        refuse(
            FAILED,
            format!(
                "docs/board.json cannot be replaced: {:?}. It was not changed. Close programs \
                 that use it and try again",
                e.kind()
            ),
        )
    };
    let write = || {
        let mut file = fs::File::create(&new)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()
    };
    let result = write().map_err(failed).and_then(|()| {
        is_unchanged().map_err(|why| refuse(FAILED, why))?;
        fs::rename(&new, board).map_err(failed)
    });
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Git leaves the size out (0) for a file that changed as it wrote the index.
    #[test]
    fn should_keep_the_line_ends_only_if_git_noted_no_usable_size() {
        let (lf, crlf) = ("{\n}\n", "{\r\n}\r\n");
        let rows = [
            (Some(lf.len()), crlf, (lf, true)),
            (Some(crlf.len()), lf, (crlf, true)),
            (None, lf, (lf, false)),
            (None, crlf, (crlf, false)),
            (Some(0), lf, (lf, true)),
            (Some(0), crlf, (crlf, false)),
            (Some(99), crlf, (crlf, false)),
        ];
        for (size, here, (content, is_certain)) in rows {
            let mut head = LastCommit {
                id: String::new(),
                board: lf.into(),
                size,
                is_board_staged: false,
                index_file: PathBuf::new(),
                index: None,
            };
            let expected = (content.to_string(), is_certain);
            assert_eq!(as_checked_out(&head, here), expected, "{size:?} {here:?}");
            // With CRLF in the commit there is nothing to choose.
            head.board = crlf.into();
            let (content, _) = as_checked_out(&head, here);
            assert_eq!(content, crlf, "{size:?} {here:?}");
        }
    }
}
