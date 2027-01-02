//! PD-BATCH-TAGS-PERMISSION-01: tags of work items through the commands, with a project on a
//! fake disk.
use std::sync::Mutex;

use eluslot_host::CompositionRoot;

use crate::commands::{batch_work_tags_core, load_local_board_core};
use crate::dispatch::DispatchHost;
use crate::dto::{BatchWorkTagsArgs, BoardView, LoadLocalBoardArgs};

struct App {
    dispatch: Mutex<DispatchHost>,
    root: CompositionRoot,
}

impl App {
    /// `/work/a` and `/work/b` have the items T-1 … T-`n`; `/work/a` is open.
    fn with(n: usize) -> Self {
        let root = CompositionRoot::boot_fake().unwrap();
        let mut app = App {
            dispatch: Mutex::new(DispatchHost::new()),
            root,
        };
        for project in ["/work/a", "/work/b"] {
            app.board(project, 1..=n);
        }
        app.open("/work/a");
        app
    }

    fn board(&self, project: &str, items: impl IntoIterator<Item = usize>) {
        let items: Vec<_> = items
            .into_iter()
            .map(|i| serde_json::json!({"id": format!("T-{i}"), "title": "t", "light": "Yellow"}))
            .collect();
        let text = serde_json::json!({"version": 1, "items": items}).to_string();
        let path = format!("{project}/docs/board.json");
        self.root.fs().write_atomic(&path, text.as_bytes()).unwrap();
    }

    fn bind(&mut self, project: &str) {
        let mut settings = self.root.host_settings().clone();
        settings.project_root = project.into();
        self.root.set_host_settings(settings).unwrap();
    }

    fn open(&mut self, project: &str) -> BoardView {
        self.bind(project);
        self.load()
    }

    fn load(&mut self) -> BoardView {
        let args = LoadLocalBoardArgs::default();
        load_local_board_core(&self.dispatch, &mut self.root, args)
            .unwrap()
            .board
    }

    fn tag(&self, ids: &[&str], bdd: &[&str], tdd: &[&str]) -> Result<BoardView, String> {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        let args = BatchWorkTagsArgs {
            work_item_ids: list(ids),
            bdd: list(bdd),
            tdd: list(tdd),
        };
        batch_work_tags_core(&self.dispatch, &self.root, args)
    }

    fn tags(&self, id: &str) -> (String, String) {
        of(&self.dispatch.lock().unwrap().get_board(), id)
    }
}

fn of(board: &BoardView, id: &str) -> (String, String) {
    let task = board.tasks.iter().find(|t| t.id == id).expect(id);
    (task.bdd.join(" "), task.tdd.join(" "))
}

fn both(bdd: &str, tdd: &str) -> (String, String) {
    (bdd.into(), tdd.into())
}

#[test]
fn tags_are_added_without_duplicates_and_an_empty_kind_stays() {
    let app = App::with(3);
    let board = app
        .tag(&["T-1", "T-2", "T-1"], &["B-1", " B-1 "], &["T-A"])
        .unwrap();
    assert_eq!(of(&board, "T-1"), both("B-1", "T-A"));
    app.tag(&["T-1"], &[], &["T-B", "T-A"]).unwrap();
    assert_eq!(app.tags("T-1"), both("B-1", "T-A T-B"));
    app.tag(&["T-1"], &["B-2", "B-1"], &[]).unwrap();
    assert_eq!(app.tags("T-1"), both("B-1 B-2", "T-A T-B"));
    assert_eq!(app.tags("T-2"), both("B-1", "T-A"));
    assert_eq!(app.tags("T-3"), both("", ""));
}

/// What the program says an item needs, and what accept and complete make of it.
fn needs(app: &App, id: &str) -> (String, String, String, usize) {
    let mut d = app.dispatch.lock().unwrap();
    let summary = serde_json::to_string(&d.get_evidence_summary(id)).unwrap();
    let accept = format!("{:?}", d.accept_work_item(id).map(|b| b.green));
    let complete = format!("{:?}", d.complete_work_item(id).map(|b| b.green));
    (summary, accept, complete, d.get_board().green)
}

#[test]
fn tags_change_nothing_about_what_an_item_needs() {
    for required in [None, Some("REQ-1")] {
        let (plain, tagged) = (App::with(1), App::with(1));
        for app in [&plain, &tagged] {
            let mut d = app.dispatch.lock().unwrap();
            if let Some(bdd) = required {
                d.set_required_bdd_for_test("T-1", vec![bdd.into()]);
                d.seed_pass_evidence_for_test("E-1", "B-PASSED");
            }
        }
        // Also the name of what is required, and of what has passed.
        for tags in [&["B-1"], &["REQ-1"], &["B-PASSED"]] {
            tagged.tag(&["T-1"], tags, &["T-A"]).unwrap();
        }
        assert_eq!(needs(&plain, "T-1"), needs(&tagged, "T-1"));
        // What is required later counts, whatever tags were there before.
        for app in [&plain, &tagged] {
            let mut d = app.dispatch.lock().unwrap();
            d.set_required_bdd_for_test("T-1", vec!["REQ-2".into()]);
        }
        assert_eq!(needs(&plain, "T-1"), needs(&tagged, "T-1"));
        assert_eq!(tagged.tags("T-1").0, "B-1 REQ-1 B-PASSED");
        assert_eq!(plain.tags("T-1").0, "", "a requirement is no tag");
    }
}

#[test]
fn another_project_starts_without_tags_and_so_does_the_way_back() {
    let mut app = App::with(1);
    app.tag(&["T-1"], &["B-1"], &["T-A"]).unwrap();
    assert_eq!(of(&app.open("/work/b"), "T-1"), both("", ""));
    assert_eq!(of(&app.open("/work/a"), "T-1"), both("", ""));
    // Also when the board of the other one cannot be read, or none is open.
    for other in ["/work/none", ""] {
        app.tag(&["T-1"], &["B-1"], &[]).unwrap();
        app.open(other);
        assert_eq!(of(&app.open("/work/a"), "T-1"), both("", ""), "{other}");
    }
    // Also when tagging is the first thing that the new project sees.
    app.tag(&["T-1"], &["B-1"], &[]).unwrap();
    app.bind("/work/b");
    let board = app.tag(&["T-1"], &["B-2"], &[]).unwrap();
    assert_eq!(of(&board, "T-1"), both("B-2", ""));
}

#[test]
fn loading_the_board_again_keeps_the_tags_of_items_that_are_still_there() {
    let mut app = App::with(2);
    app.tag(&["T-1", "T-2"], &["B-1"], &["T-A"]).unwrap();
    assert_eq!(of(&app.load(), "T-1"), both("B-1", "T-A"));
    // The same folder, written in another way.
    assert_eq!(of(&app.open("/work/a/"), "T-1"), both("B-1", "T-A"));
    for same in ["/Work/A", "\\work\\a", " /work/a "] {
        app.open(same);
        assert_eq!(
            of(&app.open("/work/a"), "T-1"),
            both("B-1", "T-A"),
            "{same}"
        );
    }
    app.board("/work/a", [1]);
    app.load();
    app.board("/work/a", [1, 2]);
    let board = app.load();
    assert_eq!(of(&board, "T-1"), both("B-1", "T-A"));
    assert_eq!(of(&board, "T-2"), both("", ""), "a new item of an old name");
    // A board that cannot be read says nothing about which items there are.
    let path = "/work/a/docs/board.json";
    let good = app.root.fs().read(path).unwrap();
    app.root.fs().write_atomic(path, b"{").unwrap();
    assert!(app.load().tasks.is_empty());
    app.root.fs().write_atomic(path, &good).unwrap();
    assert_eq!(of(&app.load(), "T-1"), both("B-1", "T-A"));
}

fn refused(app: &App, ids: &[&str], bdd: &[&str], tdd: &[&str], why: &str) {
    let before = app.dispatch.lock().unwrap().get_board();
    let err = app.tag(ids, bdd, tdd).unwrap_err();
    assert!(err.contains(why), "{err}");
    assert!(err.chars().count() < 120, "{err}");
    assert!(!err.chars().any(char::is_control), "{err:?}");
    assert_eq!(app.dispatch.lock().unwrap().get_board(), before);
}

#[test]
fn up_to_200_items_at_a_time() {
    let app = App::with(201);
    let ids: Vec<String> = (1..=201).map(|i| format!("T-{i}")).collect();
    let mut ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    refused(&app, &ids, &["B-1"], &[], "最多 200 個工項");
    ids[200] = "T-1";
    app.tag(&ids, &["B-1"], &[]).unwrap();
    assert_eq!(app.tags("T-200"), both("B-1", ""));
}

#[test]
fn up_to_20_tags_of_a_kind_for_an_item_counted_after_adding() {
    let app = App::with(2);
    let names: Vec<String> = (0..21).map(|i| format!("B-{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    refused(&app, &["T-1"], &names, &[], "最多 20 個 BDD 標籤");
    refused(&app, &["T-1"], &[], &names, "最多 20 個 TDD 標籤");
    app.tag(&["T-2"], &names[..20], &names[..20]).unwrap();
    app.tag(&["T-2"], &names[5..20], &[]).unwrap();
    // T-1 alone could take it, and T-2 the other kind.
    refused(&app, &["T-1", "T-2"], &names[20..], &["X"], "T-2");
    refused(&app, &["T-1", "T-2"], &[], &names[20..], "最多 20 個 TDD");
    assert_eq!(app.tags("T-1"), both("", ""));
}

#[test]
fn up_to_100_characters_for_a_tag() {
    let app = App::with(1);
    app.tag(&["T-1"], &[&"x".repeat(100)], &[]).unwrap();
    let long = "y".repeat(101);
    refused(&app, &["T-1"], &[&long], &[], "最多 100 個字元");
    refused(&app, &["T-1"], &[], &[&long], "最多 100 個字元");
    // 60 characters in 180 bytes are not too long; they are refused for what they are.
    refused(&app, &["T-1"], &[&"標".repeat(60)], &[], "只能用");
}

#[test]
fn one_wrong_entry_changes_nothing() {
    let app = App::with(2);
    app.tag(&["T-1"], &["B-0"], &["T-0"]).unwrap();
    let many = "長".repeat(300);
    for (ids, bdd, tdd, why) in [
        (
            &["T-1", "T-9"][..],
            &["B-1"][..],
            &[][..],
            "未知工項「T-9」：這個專案的看板檔裡沒有它，只在場景裡的工項不能加標籤",
        ),
        (&["T-1", &many], &["B-1"], &[], "未知工項"),
        (&["T-1", "T\u{7}\n"], &["B-1"], &[], "未知工項"),
        (&["T-1", " "], &["B-1"], &[], "工項編號是空白"),
        (&[], &["B-1"], &[], "未指定工項"),
        (&["T-1"], &[], &[], "至少需一個 BDD 或 TDD 標籤"),
        (&["T-1"], &["B-1", ""], &[], "非法BDD標籤：有一個是空白"),
        (&["T-1"], &["B-1"], &["a b"], "非法TDD標籤「a b」"),
        (&["T-1"], &["B-1", "a\u{0}b"], &[], "只能用"),
        (&["T-1"], &["a,b"], &[], "只能用"),
        (&["T-1"], &["<b>"], &[], "只能用"),
    ] {
        refused(&app, ids, bdd, tdd, why);
    }
    assert_eq!(app.tags("T-1"), both("B-0", "T-0"));
    assert_eq!(app.tags("T-2"), both("", ""));
}

#[test]
fn nothing_is_written_to_the_project() {
    let mut app = App::with(1);
    let path = "/work/a/docs/board.json";
    let before = app.root.fs().read(path).unwrap();
    app.tag(&["T-1"], &["B-1"], &["T-A"]).unwrap();
    app.load();
    assert_eq!(app.root.fs().read(path).unwrap(), before);
}
