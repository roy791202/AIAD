//! PD-GIT-CONFLICT-SAVE-01: what a save of a conflicted file or of `.gitignore` is based on.
//! Only repositories in a temporary folder.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    use eluslot_ports::{GitConflictFile, GitPort, GitWriteApproval, GitWritePort};
    use eluslot_spec::packet::source_sha256;

    use crate::text_form::MAX_TEXT_BYTES;
    use crate::{StdGit, StdGitWrite};

    struct Repo(PathBuf);

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Repo {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("eluslot-git-file-{}-{number}", std::process::id());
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

        /// `None` when git refuses.
        fn try_git(&self, args: &[&str]) -> Option<String> {
            let mut command = Command::new("git");
            let out = command.arg("-C").arg(&self.0).args(args).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            out.status.success().then_some(text)
        }

        fn git(&self, args: &[&str]) -> String {
            self.try_git(args).unwrap_or_else(|| panic!("git {args:?}"))
        }

        fn write(&self, rel: &str, contents: impl AsRef<[u8]>) {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }

        fn commit(&self) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", "x"]);
        }

        /// Merges two changes of the same files; `None` is a removed file.
        fn conflict(files: &[Changed]) -> Self {
            let repo = Self::new();
            let write = |side: fn(&Changed) -> Option<Vec<u8>>| {
                for file in files {
                    match side(file) {
                        Some(contents) => repo.write(file.0, contents),
                        None => fs::remove_file(repo.0.join(file.0)).unwrap(),
                    }
                }
                repo.commit();
            };
            write(|_| Some(b"base\n".to_vec()));
            repo.git(&["checkout", "-q", "-b", "other"]);
            write(|file| file.2.map(<[u8]>::to_vec));
            repo.git(&["checkout", "-q", "main"]);
            write(|file| file.1.map(<[u8]>::to_vec));
            assert!(repo.try_git(&["merge", "-q", "other"]).is_none());
            repo
        }

        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }

        fn files(&self) -> Vec<GitConflictFile> {
            StdGit::new().conflicts(self.path()).unwrap().files
        }

        fn file(&self, rel: &str) -> GitConflictFile {
            let found = self.files().into_iter().find(|f| f.path == rel);
            found.unwrap_or_else(|| panic!("{rel} is not listed"))
        }

        fn confirm(&self, rel: &str) -> Result<(), String> {
            let done = StdGit::new().confirm_conflict(self.path(), rel);
            done.map_err(|e| e.to_string())
        }
    }

    impl Repo {
        /// Path, code and former path of every changed file.
        fn status(&self) -> Vec<(String, String, Option<String>)> {
            let found = StdGit::new().status(self.path()).unwrap().entries;
            let mut all: Vec<_> = found
                .into_iter()
                .map(|e| (e.path, e.code, e.from))
                .collect();
            all.sort();
            all
        }

        fn unstage(&self, rel: &str) -> Result<(), String> {
            let done =
                StdGitWrite::new().unstage_file(self.path(), rel, GitWriteApproval::granted());
            done.map_err(|e| e.to_string())
        }

        fn stage(&self, rel: &str) -> Result<(), String> {
            let done = StdGitWrite::new().stage_file(self.path(), rel, GitWriteApproval::granted());
            done.map_err(|e| e.to_string())
        }

        /// Stages the whole diff that git gives for this file.
        fn stage_patch(&self, rel: &str) -> Result<(), String> {
            let patch = StdGit::new().diff(self.path(), Some(rel)).unwrap();
            let digest = source_sha256(&fs::read(self.0.join(rel)).unwrap());
            let write = StdGitWrite::new();
            let done = write.stage_hunk(
                self.path(),
                rel,
                &patch,
                &digest,
                GitWriteApproval::granted(),
            );
            done.map_err(|e| e.to_string())
        }

        fn staged_names(&self) -> String {
            self.git(&["diff", "--cached", "--name-status", "--no-renames", "-z"])
                .replace('\0', " ")
        }
    }

    /// A path, the change that is staged, and the codes that are left without it.
    type Unstaged<'a> = (&'a str, &'a dyn Fn(), &'a [&'a str]);

    /// The contents of a file on one side of a merge.
    type Side<'a> = Option<&'a [u8]>;
    /// A file with its contents in `main` and in the merged branch.
    type Changed<'a> = (&'a str, Side<'a>, Side<'a>);

    const OURS: Side = Some(b"ours\n");
    const THEIRS: Side = Some(b"theirs\n");

    #[cfg(windows)]
    fn link_folder(link: &Path, target: &Path) {
        let done = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }
    #[cfg(unix)]
    fn link_folder(link: &Path, target: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    #[test]
    fn only_a_file_that_is_in_conflict_now_is_confirmed() {
        let repo = Repo::conflict(&[("a.txt", OURS, THEIRS), ("src/中文 檔.txt", OURS, THEIRS)]);
        repo.write("other.txt", "x");
        repo.confirm("a.txt").unwrap();
        repo.confirm("src/中文 檔.txt").unwrap();
        for rel in [
            "other.txt",
            "missing.txt",
            "src",
            "A.TXT",
            "a.txt ",
            "src/a.txt",
        ] {
            let refused = repo.confirm(rel).unwrap_err();
            assert!(refused.contains("不在衝突狀態"), "{rel}: {refused}");
        }
        repo.write("a.txt", "done\n");
        repo.git(&["add", "--", "a.txt"]);
        assert!(repo.confirm("a.txt").unwrap_err().contains("不在衝突狀態"));
        repo.confirm("src/中文 檔.txt").unwrap();
    }

    #[test]
    fn a_path_outside_the_files_of_the_project_is_refused() {
        let repo = Repo::conflict(&[("a.txt", OURS, THEIRS)]);
        let absolute = repo.0.join("a.txt").to_str().unwrap().replace('\\', "/");
        for rel in [
            "",
            " ",
            ".",
            "..",
            "../a.txt",
            "b/../a.txt",
            "./a.txt",
            "b\\a.txt",
            "/a.txt",
            "-A",
            "a.txt:s",
            "a\nb",
            &absolute,
        ] {
            let refused = repo.confirm(rel).unwrap_err();
            assert!(refused.contains("相對路徑"), "{rel:?}: {refused}");
        }
        for rel in [".git/config", ".GIT/config", "a/.git/x", ".git"] {
            let refused = repo.confirm(rel).unwrap_err();
            assert!(refused.contains(".git"), "{rel:?}: {refused}");
        }
    }

    #[test]
    fn a_folder_that_is_not_the_top_of_the_worktree_is_refused() {
        let repo = Repo::conflict(&[("src/a.txt", OURS, THEIRS)]);
        let git = StdGit::new();
        let below = repo.0.join("src");
        let refused = git.confirm_conflict(below.to_str().unwrap(), "a.txt");
        assert!(refused.unwrap_err().to_string().contains("最上層"));
        let other =
            Repo(std::env::temp_dir().join(format!("eluslot-no-git-{}", std::process::id())));
        fs::create_dir_all(&other.0).unwrap();
        assert!(other.confirm("a.txt").is_err());
        assert!(git.backup_folder(other.path(), "a.txt").is_err());
    }

    #[test]
    fn a_link_on_the_way_is_refused() {
        let repo = Repo::conflict(&[("a/b/c.txt", OURS, THEIRS)]);
        repo.confirm("a/b/c.txt").unwrap();
        for part in ["a/b", "a"] {
            let place = part.split('/').fold(repo.0.clone(), |p, s| p.join(s));
            let moved = repo.0.join("moved");
            fs::rename(&place, &moved).unwrap();
            link_folder(&place, &moved);
            let refused = repo.confirm("a/b/c.txt").unwrap_err();
            assert!(refused.contains("連結"), "{part}: {refused}");
            // Only the link goes, not what it points to.
            fs::remove_dir(&place)
                .or_else(|_| fs::remove_file(&place))
                .unwrap();
            fs::rename(&moved, &place).unwrap();
        }
        let file = repo.0.join("a/b/c.txt");
        fs::remove_file(&file).unwrap();
        repo.confirm("a/b/c.txt").unwrap();
        fs::create_dir(&file).unwrap();
        assert!(repo.confirm("a/b/c.txt").unwrap_err().contains("不是檔案"));
    }

    #[test]
    fn a_conflict_after_a_stash_can_be_staged() {
        let repo = Repo::new();
        repo.write("a.txt", "base\n");
        repo.commit();
        repo.write("a.txt", "mine\n");
        repo.git(&["stash"]);
        repo.write("a.txt", "other\n");
        repo.commit();
        assert!(repo.try_git(&["stash", "pop"]).is_none());
        repo.write("a.txt", "done\n");
        let write = StdGitWrite::new();
        let save = |rel| write.conflict_save(repo.path(), rel, GitWriteApproval::granted());
        save("a.txt").unwrap();
        assert_eq!(repo.git(&["ls-files", "-u"]), "");
        let again = save("a.txt").unwrap_err().to_string();
        assert!(again.contains("不在衝突狀態"), "{again}");
    }

    #[test]
    fn only_the_named_file_is_staged() {
        let repo = Repo::conflict(&[("[ab].txt", OURS, THEIRS), ("a.txt", OURS, THEIRS)]);
        repo.write("[ab].txt", "done\n");
        repo.write("a.txt", "still open\n");
        let write = StdGitWrite::new();
        let save = write.conflict_save(repo.path(), "[ab].txt", GitWriteApproval::granted());
        save.unwrap();
        assert!(repo.confirm("[ab].txt").is_err());
        repo.confirm("a.txt").unwrap();
    }

    #[test]
    fn a_binary_file_or_one_with_markers_is_not_staged() {
        let repo = Repo::conflict(&[("a.txt", OURS, THEIRS)]);
        let write = StdGitWrite::new();
        let save = || write.conflict_save(repo.path(), "a.txt", GitWriteApproval::granted());
        for (contents, why) in [
            (&b"a\0b"[..], "二進位"),
            (b"\xa4\xe5\n<<<<<<< HEAD\n", "衝突標記"),
            (b"a\r\n=======\r\n", "衝突標記"),
            (b">>>>>>> other", "衝突標記"),
        ] {
            repo.write("a.txt", contents);
            let refused = save().unwrap_err().to_string();
            assert!(refused.contains(why), "{refused}");
            repo.confirm("a.txt").unwrap();
        }
        fs::remove_file(repo.0.join("a.txt")).unwrap();
        assert!(save().unwrap_err().to_string().contains("檔案不存在"));
        // Another encoding, resolved with another program.
        repo.write("a.txt", b"\xa4\xe5\n");
        save().unwrap();
    }

    #[test]
    fn copies_go_where_git_does_not_add_them() {
        let repo = Repo::new();
        repo.write("a.txt", "x");
        repo.commit();
        let git = StdGit::new();
        let folder = PathBuf::from(git.backup_folder(repo.path(), "a.txt").unwrap());
        assert!(folder.is_absolute(), "{folder:?}");
        assert!(folder.starts_with(repo.0.join(".git")), "{folder:?}");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt.1"), "x").unwrap();
        assert_eq!(repo.git(&["status", "--porcelain", "--ignored"]), "");

        // A second worktree is removed together with its own git folder, the copies stay.
        let second = Repo(repo.0.with_extension("second"));
        repo.git(&["worktree", "add", "-q", second.path(), "-b", "second"]);
        let found = PathBuf::from(git.backup_folder(second.path(), "a.txt").unwrap());
        assert_eq!(
            found.canonicalize().unwrap(),
            folder.canonicalize().unwrap()
        );

        fs::remove_dir_all(&folder).unwrap();
        let other = Repo::new();
        link_folder(&folder, &other.0);
        let refused = git
            .backup_folder(repo.path(), "a.txt")
            .unwrap_err()
            .to_string();
        assert!(refused.contains("連結"), "{refused}");
    }

    #[test]
    fn a_conflict_names_the_version_on_the_disk() {
        let repo = Repo::conflict(&[("a.txt", OURS, THEIRS), ("src/中文 檔.txt", OURS, None)]);
        let found = repo.file("a.txt");
        assert_eq!(
            (found.ours.as_str(), found.theirs.as_str()),
            ("ours\n", "theirs\n")
        );
        let on_disk = fs::read(repo.0.join("a.txt")).unwrap();
        assert_eq!(found.digest, Some(source_sha256(&on_disk)));
        assert_eq!((found.note.as_str(), found.code.as_str()), ("", "UU"));
        let found = repo.file("src/中文 檔.txt");
        assert_eq!((found.ours.as_str(), found.code.as_str()), ("ours\n", "UD"));
        assert_eq!(found.note, "");

        fs::remove_file(repo.0.join("a.txt")).unwrap();
        let found = repo.file("a.txt");
        assert_eq!((found.digest, found.note.as_str()), (None, ""));
    }

    #[test]
    fn a_file_that_cannot_be_edited_here_says_why() {
        let large = "a line\n".repeat(60_000);
        let repo = Repo::conflict(&[
            ("binary", Some(b"a\0b"), Some(b"a\0c")),
            ("crlf", Some(b"a\r\nb\r\n"), Some(b"a\r\nc\r\n")),
            ("encoded", Some(b"\xa4\xa4\n"), Some(b"\xa4\xe5\n")),
            ("large", Some(large.as_bytes()), THEIRS),
            ("side", Some(b"\xa4\xa4\n"), THEIRS),
        ]);
        assert_eq!(repo.file("crlf").ours, "a\r\nb\r\n");
        repo.write("crlf", "a\r\nb\r\n");
        repo.write("side", "utf-8\n");
        for (rel, why) in [
            ("binary", "二進位"),
            ("encoded", "UTF-8"),
            ("large", "太大"),
            ("side", "UTF-8"),
        ] {
            let found = repo.file(rel);
            assert!(found.note.contains(why), "{rel}: {}", found.note);
        }
        assert_eq!(repo.file("crlf").note, "");
        repo.write("crlf", "a\r\nb\n");
        assert!(repo.file("crlf").note.contains("換行"));
        repo.write("crlf", vec![b'a'; MAX_TEXT_BYTES + 1]);
        let found = repo.file("crlf");
        assert!(found.note.contains("1 MB"), "{}", found.note);
        assert_eq!(found.digest, None, "it is not read");
    }

    #[test]
    fn a_file_is_listed_with_its_exact_name() {
        let repo = Repo::conflict(&[
            (" x.txt", OURS, THEIRS),
            ("src/ y.txt", OURS, THEIRS),
            ("z.txt", OURS, THEIRS),
        ]);
        assert!(repo.file(" x.txt").note.contains("空白"));
        assert_eq!(repo.file("src/ y.txt").note, "");
        assert_eq!(repo.file("z.txt").note, "");
        assert_eq!(repo.files().len(), 3);
    }

    #[test]
    fn files_after_the_shown_ones_cannot_be_edited_yet() {
        let names: Vec<String> = (10..43).map(|n| format!("f{n}")).collect();
        let files: Vec<_> = names.iter().map(|n| (n.as_str(), OURS, THEIRS)).collect();
        let repo = Repo::conflict(&files);
        let found = repo.files();
        assert_eq!(found.len(), 33);
        assert!(found[..32]
            .iter()
            .all(|f| f.note.is_empty() && f.ours == "ours\n"));
        assert!(found[32].note.contains("先解決"), "{}", found[32].note);
    }

    #[test]
    fn the_ignore_list_comes_whole_with_its_version_or_with_the_reason() {
        let repo = Repo::new();
        let settings = || StdGit::new().settings(repo.path()).unwrap();
        let found = settings();
        assert_eq!((found.ignore.as_str(), found.ignore_digest), ("", None));
        assert_eq!(found.ignore_note, "");

        let long = "# 中文\r\nfolder/\r\n".repeat(4_000);
        repo.write(".gitignore", &long);
        let found = settings();
        assert!(found.ignore == long, "nothing is cut off");
        assert_eq!(found.ignore_digest, Some(source_sha256(long.as_bytes())));
        assert_eq!(found.ignore_note, "");

        for (contents, why) in [
            (b"\xa4\xe5\n".to_vec(), "UTF-8"),
            (b"a\0".to_vec(), "二進位"),
            (vec![b'a'; MAX_TEXT_BYTES + 1], "1 MB"),
        ] {
            repo.write(".gitignore", contents);
            let found = settings();
            assert!(found.ignore_note.contains(why), "{}", found.ignore_note);
            assert_eq!(found.ignore, "", "no changed text to save");
        }
    }

    #[test]
    fn files_are_shown_as_git_reports_them() {
        let repo = Repo::new();
        let long = "1\n2\n3\n4\n5\n6\n7\n8\n";
        for rel in [
            "edit.txt",
            "both.txt",
            "gone.txt",
            "removed.txt",
            "old 名.txt",
            "again.txt",
        ] {
            repo.write(rel, format!("{rel}\n{long}"));
        }
        repo.write("staged.txt", "x\n");
        repo.commit();
        repo.write("edit.txt", "1\n");
        repo.write("staged.txt", "y\n");
        repo.write("both.txt", "1\n");
        repo.write(" new 檔.txt", "1\n");
        repo.write("twice.txt", "1\n");
        repo.git(&["add", "staged.txt", "both.txt", " new 檔.txt", "twice.txt"]);
        repo.write("both.txt", "2\n");
        repo.write("twice.txt", "2\n");
        repo.git(&["rm", "-q", "gone.txt"]);
        fs::remove_file(repo.0.join("removed.txt")).unwrap();
        fs::create_dir(repo.0.join("新 夾")).unwrap();
        repo.git(&["mv", "old 名.txt", "新 夾/new 名.txt"]);
        repo.git(&["mv", "again.txt", "moved.txt"]);
        repo.write("moved.txt", format!("again.txt\n{long}9\n"));
        repo.write("中文 檔.txt", "x");
        let expected = [
            (" new 檔.txt", "A ", None),
            ("both.txt", "MM", None),
            ("edit.txt", " M", None),
            ("gone.txt", "D ", None),
            ("moved.txt", "RM", Some("again.txt")),
            ("removed.txt", " D", None),
            ("staged.txt", "M ", None),
            ("twice.txt", "AM", None),
            ("中文 檔.txt", "??", None),
            ("新 夾/new 名.txt", "R ", Some("old 名.txt")),
        ];
        let expected = expected.map(|(path, code, from)| {
            (path.to_string(), code.to_string(), from.map(str::to_string))
        });
        assert_eq!(repo.status(), expected);

        let repo = Repo::conflict(&[("a.txt", OURS, THEIRS), ("b.txt", None, THEIRS)]);
        let codes: Vec<_> = repo.status().into_iter().map(|found| found.1).collect();
        assert_eq!(codes, ["UU", "DU"]);
    }

    #[test]
    fn one_file_is_unstaged_and_the_others_stay() {
        let repo = Repo::new();
        let long = "1\n2\n3\n4\n5\n6\n7\n8\n";
        repo.write("keep.txt", "x");
        repo.write("gone 檔.txt", "x");
        repo.write("old.txt", long);
        repo.write("1.txt", "x");
        repo.write("[1].txt", "x");
        repo.commit();
        let cases: [Unstaged; 5] = [
            (
                "gone 檔.txt",
                &|| fs::remove_file(repo.0.join("gone 檔.txt")).unwrap(),
                &[" D"],
            ),
            (" new.txt", &|| repo.write(" new.txt", "x"), &["??"]),
            ("[1].txt", &|| repo.write("[1].txt", "y"), &[" M"]),
            (
                "new name.txt",
                &|| fs::rename(repo.0.join("old.txt"), repo.0.join("new name.txt")).unwrap(),
                &["??", " D"],
            ),
            ("中文/檔.txt", &|| repo.write("中文/檔.txt", "x"), &["??"]),
        ];
        for (rel, change, left) in cases {
            repo.write("keep.txt", "changed");
            repo.write("1.txt", "changed");
            change();
            repo.git(&["add", "-A"]);
            repo.unstage(rel).unwrap();
            assert_eq!(repo.staged_names(), "M 1.txt M keep.txt ", "{rel}");
            let mut codes: Vec<_> = repo.status().into_iter().map(|found| found.1).collect();
            codes.retain(|code| code != "M ");
            assert_eq!(codes, left, "{rel}");
            repo.git(&["reset", "-q", "--hard"]);
            repo.git(&["clean", "-q", "-fd"]);
        }
        assert!(repo.unstage("no such.txt").is_err());

        let fresh = Repo::new();
        fresh.write("a.txt", "x");
        fresh.write("b.txt", "x");
        fresh.git(&["add", "-A"]);
        fresh.unstage("a.txt").unwrap();
        assert_eq!(fresh.git(&["ls-files"]), "b.txt\n");
    }

    #[test]
    fn exactly_the_named_file_is_shown() {
        let repo = Repo::new();
        repo.write("[1].txt", "x\n");
        repo.write("1.txt", "x\n");
        repo.commit();
        repo.write("[1].txt", "y\n");
        repo.write("1.txt", "z\n");
        let shown = StdGit::new().diff(repo.path(), Some("[1].txt")).unwrap();
        assert!(shown.contains("+y") && !shown.contains("+z"), "{shown}");
    }

    #[test]
    fn exactly_the_named_file_is_staged() {
        let repo = Repo::new();
        for rel in [" x.txt", "x.txt", "[1].txt", "1.txt"] {
            repo.write(rel, "x");
        }
        repo.stage(" x.txt").unwrap();
        repo.stage("[1].txt").unwrap();
        assert_eq!(repo.staged_names(), "A  x.txt A [1].txt ");
    }

    #[test]
    fn a_text_patch_of_git_is_staged_for_every_name_content_and_setting() {
        let settings = [
            ("diff.noprefix", "true"),
            ("diff.mnemonicPrefix", "true"),
            ("color.ui", "always"),
            ("apply.whitespace", "fix"),
            ("diff.suppressBlankEmpty", "true"),
            ("core.autocrlf", "true"),
        ];
        let contents = [
            ("-- a\n-- b\n", "-- c\n++ d\n"),
            ("a\n\n\n", "b\n\n\n"),
            (
                "a\n",
                "a \n\tbinary files here\nrename from x\nGIT binary patch\n",
            ),
            ("a\r\nb\r\n", "a\r\nc\r\n"),
            ("a", "b"),
            ("甲\n", "乙\n"),
        ];
        for configured in [false, true] {
            let repo = Repo::new();
            let names = ["a.txt", " 中文 檔.txt", "a/a/x y.txt", "[1].txt"];
            let files = names.iter().flat_map(|name| {
                let each = contents.iter().enumerate();
                each.map(move |(n, text)| (format!("{name}{n}"), text))
            });
            let files: Vec<_> = files.collect();
            files.iter().for_each(|(rel, text)| repo.write(rel, text.0));
            repo.commit();
            for (key, value) in settings.iter().filter(|_| configured) {
                repo.git(&["config", key, value]);
            }
            files.iter().for_each(|(rel, text)| repo.write(rel, text.1));
            for (rel, text) in &files {
                let staged = repo.stage_patch(rel);
                staged.unwrap_or_else(|e| panic!("{rel:?} {text:?} {configured}: {e}"));
                let left = repo.git(&["--literal-pathspecs", "diff", "--name-only", "--", rel]);
                assert_eq!(left, "", "{rel:?} {text:?} {configured}");
            }
            let staged = repo.git(&["diff", "--cached", "--name-only"]);
            assert_eq!(staged.lines().count(), files.len());
        }
    }

    #[test]
    fn a_hunk_of_a_file_that_changed_is_refused_in_the_language_of_the_user() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.write("b.txt", "1\n");
        repo.commit();
        repo.write("a.txt", "2\n");
        let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
        let seen = source_sha256(b"2\n");
        let stage = |rel: &str, digest: &str| {
            let write = StdGitWrite::new();
            let done = write.stage_hunk(
                repo.path(),
                rel,
                &patch,
                digest,
                GitWriteApproval::granted(),
            );
            done.unwrap_err().to_string()
        };
        repo.write("a.txt", "3\n");
        let error = stage("a.txt", &seen);
        assert!(error.contains("檔案在顯示之後已變更"), "{error}");
        repo.git(&["add", "a.txt"]);
        repo.write("a.txt", "2\n");
        let error = stage("a.txt", &seen);
        assert!(error.contains("暫存區在顯示之後已變更"), "{error}");
        assert_eq!(repo.git(&["show", ":a.txt"]), "3\n");
        // The patch names another file, where it would fit.
        repo.git(&["reset", "-q", "a.txt"]);
        repo.write("b.txt", "2\n");
        let error = stage("b.txt", &seen);
        assert!(error.contains("does not match"), "{error}");
        assert_eq!(repo.staged_names(), "");
    }
}
