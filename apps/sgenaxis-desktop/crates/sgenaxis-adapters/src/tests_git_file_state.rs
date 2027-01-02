//! PD-GIT-CONFLICT-SAVE-01: what a save of a conflicted file or of `.gitignore` is based on.
//! Only repositories in a temporary folder.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    use eluslot_ports::{
        GitConflictFile, GitIndexCommitPort, GitPort, GitWriteApproval, GitWritePort,
    };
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
            self.stage_shown(rel, &patch, &digest, &self.entry(rel))
        }

        fn stage_shown(
            &self,
            rel: &str,
            patch: &str,
            digest: &str,
            entry: &str,
        ) -> Result<(), String> {
            let write = StdGitWrite::new();
            let approval = GitWriteApproval::granted();
            let done = write.stage_hunk(self.path(), rel, patch, digest, entry, approval);
            done.map_err(|e| e.to_string())
        }

        /// Mode and blob in the index; empty without an entry.
        fn entry(&self, rel: &str) -> String {
            let found = StdGit::new().index_entry(self.path(), rel).unwrap();
            found.unwrap_or_default()
        }

        fn index_bytes(&self) -> Vec<u8> {
            fs::read(self.0.join(".git/index")).unwrap()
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
        let entry = repo.entry("a.txt");
        let stage =
            |rel: &str, digest: &str| repo.stage_shown(rel, &patch, digest, &entry).unwrap_err();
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

    /// The same lines many times, so that a hunk fits at other places too.
    fn same(changes: &[(usize, &str)]) -> String {
        let line = |n| match changes.iter().find(|(at, _)| *at == n) {
            Some((_, new)) => new.to_string(),
            None => format!("same {}\n", n % 10),
        };
        (0..60).map(line).collect()
    }

    #[test]
    fn a_hunk_is_only_staged_over_the_index_that_was_shown() {
        let repo = Repo::new();
        repo.write("a.txt", same(&[]));
        repo.commit();
        let wanted = same(&[(40, "new\n")]);
        let moved = same(&[(3, "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n")]);
        repo.write("a.txt", &wanted);
        let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
        let digest = source_sha256(wanted.as_bytes());
        let entry = repo.entry("a.txt");
        let outside: [(&str, &dyn Fn()); 5] = [
            ("暫存區在顯示之後已變更", &|| {
                repo.write("a.txt", &moved);
                repo.git(&["add", "a.txt"]);
                repo.write("a.txt", &wanted);
            }),
            ("暫存區在顯示之後已變更", &|| {
                repo.git(&["update-index", "--chmod=+x", "a.txt"]);
            }),
            ("暫存區在顯示之後已變更", &|| {
                repo.git(&["rm", "-q", "--cached", "a.txt"]);
            }),
            ("已經在暫存區", &|| {
                repo.git(&["add", "a.txt"]);
            }),
            // Another change was staged together with this one.
            ("暫存區在顯示之後已變更", &|| {
                repo.write("a.txt", same(&[(5, "more\n"), (40, "new\n")]));
                repo.git(&["add", "a.txt"]);
                repo.write("a.txt", &wanted);
            }),
        ];
        for (n, (why, change)) in outside.iter().enumerate() {
            change();
            let before = repo.index_bytes();
            let error = repo.stage_shown("a.txt", &patch, &digest, &entry);
            let error = error.expect_err(&format!("{n}"));
            assert!(error.contains(why), "{n}: {error}");
            assert!(repo.index_bytes() == before, "{n}: the index stays");
            repo.git(&["reset", "-q"]);
        }
        let error = repo.stage_shown("a.txt", &patch, &digest, "").unwrap_err();
        assert!(error.contains("暫存區"), "{error}");
        repo.stage_shown("a.txt", &patch, &digest, &entry).unwrap();
        assert_eq!(repo.git(&["show", ":a.txt"]), wanted);
        // The same again: it is there, but not because of this.
        let error = repo.stage_shown("a.txt", &patch, &digest, &entry);
        assert!(error.unwrap_err().contains("已經在暫存區"));
    }

    #[test]
    fn a_hunk_that_is_staged_with_or_without_the_others_is_named() {
        let repo = Repo::new();
        repo.write("a.txt", same(&[]));
        repo.commit();
        let (first, both) = (same(&[(5, "new\n")]), same(&[(5, "new\n"), (40, "new\n")]));
        repo.write("a.txt", &both);
        let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
        let second = patch.match_indices("@@ -").nth(1).unwrap().0;
        let digest = source_sha256(both.as_bytes());
        let entry = repo.entry("a.txt");
        for staged in [&first, &both] {
            repo.write("a.txt", staged);
            repo.git(&["add", "a.txt"]);
            repo.write("a.txt", &both);
            let error = repo.stage_shown("a.txt", &patch[..second], &digest, &entry);
            let error = error.unwrap_err();
            assert!(error.contains("已經在暫存區"), "{error}");
            assert_eq!(&repo.git(&["show", ":a.txt"]), staged);
        }
    }

    #[test]
    fn a_file_that_git_was_told_to_leave_alone_meanwhile_is_not_staged() {
        for flag in ["--skip-worktree", "--assume-unchanged"] {
            let repo = Repo::new();
            repo.write("a.txt", "1\n");
            repo.commit();
            repo.write("a.txt", "2\n");
            let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
            repo.git(&["update-index", flag, "a.txt"]);
            let before = repo.index_bytes();
            let digest = source_sha256(b"2\n");
            let error = repo.stage_shown("a.txt", &patch, &digest, &repo.entry("a.txt"));
            let error = error.expect_err(flag);
            assert!(error.contains("暫存區在顯示之後已變更"), "{error}");
            assert!(repo.index_bytes() == before, "{flag}");
        }
    }

    #[test]
    fn a_rename_is_not_unstaged_over_a_file_that_came_meanwhile() {
        let repo = Repo::new();
        repo.write("f", "1\n");
        repo.commit();
        fs::remove_file(repo.0.join("f")).unwrap();
        repo.write("f/a", "1\n");
        repo.write("f/b", "other\n");
        repo.git(&["add", "-A"]);
        let before = repo.index_bytes();
        let git = StdGitWrite::new();
        let done = crate::std_git_hunk::unstage_nested_rename(&git, repo.path(), "f/a", "f");
        assert!(done.unwrap_err().to_string().contains("已變更"));
        assert!(repo.index_bytes() == before);
    }

    #[test]
    fn nobody_else_writes_the_index_while_a_hunk_is_staged() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.write("b.txt", "1\n");
        repo.commit();
        repo.write("a.txt", "2\n");
        repo.write("b.txt", "2\n");
        // Git runs this after it has written an index; here it is the user's other program.
        let hook = "#!/bin/sh\nunset GIT_INDEX_FILE\ngit add b.txt 2>/dev/null\necho $? >>tried\n";
        repo.write(".git/hooks/post-index-change", hook);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let hook = repo.0.join(".git/hooks/post-index-change");
            fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        repo.stage_patch("a.txt").unwrap();
        let tried = fs::read_to_string(repo.0.join("tried")).unwrap();
        assert!(tried.lines().all(|code| code == "128"), "{tried}");
        assert_eq!(repo.staged_names(), "M a.txt ");
        let left: Vec<_> = fs::read_dir(repo.0.join(".git"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.contains("index"))
            .collect();
        assert_eq!(left, ["index"]);
    }

    #[test]
    fn a_hunk_that_does_not_fit_where_it_says_is_not_staged() {
        let repo = Repo::new();
        repo.write("a.txt", same(&[]));
        repo.write("b.txt", "x\n");
        repo.commit();
        let wanted = same(&[(40, "new\n")]);
        repo.write("a.txt", &wanted);
        let digest = source_sha256(wanted.as_bytes());
        let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
        assert!(patch.contains("@@ -38,7 +38,7 @@"), "{patch}");
        // Git itself takes the nearest place where the lines are; the page showed another one.
        for header in [
            "@@ -36,7 +36,7 @@",
            "@@ -39,7 +39,7 @@",
            "@@ -90,7 +90,7 @@",
            "@@ -0,7 +0,7 @@",
        ] {
            let other = patch.replace("@@ -38,7 +38,7 @@", header);
            let before = repo.index_bytes();
            let error = repo.stage_shown("a.txt", &other, &digest, &repo.entry("a.txt"));
            let error = error.expect_err(header);
            assert!(error.contains("沒有暫存"), "{header}: {error}");
            assert!(repo.index_bytes() == before, "{header}");
        }
        assert_eq!(repo.staged_names(), "");
    }

    #[test]
    fn a_staged_hunk_keeps_the_mode_and_every_other_entry() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.write("b.txt", "1\n");
        repo.write("c.txt", "1\n");
        repo.git(&["add", "-A"]);
        repo.git(&["update-index", "--chmod=+x", "a.txt"]);
        repo.git(&["commit", "-q", "-m", "x"]);
        repo.write("a.txt", "2\n");
        repo.write("b.txt", "2\n");
        repo.git(&["add", "b.txt"]);
        // Changed right after it was staged, with the same size: git must still see it.
        repo.write("b.txt", "3\n");
        repo.stage_patch("a.txt").unwrap();
        assert!(repo.entry("a.txt").starts_with("100755 "));
        assert_eq!(repo.git(&["show", ":a.txt"]), "2\n");
        assert_eq!(repo.git(&["show", ":b.txt"]), "2\n");
        // Even when file and index have the very same time.
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let set_time = |rel: &str| {
            let file = fs::File::options().write(true).open(repo.0.join(rel));
            file.unwrap().set_modified(time).unwrap();
        };
        repo.write("c.txt", "2\n");
        set_time("c.txt");
        repo.git(&["add", "c.txt"]);
        repo.write("c.txt", "3\n");
        set_time("c.txt");
        set_time(".git/index");
        repo.write("a.txt", "3\n");
        repo.stage_patch("a.txt").unwrap();
        let codes: Vec<_> = repo.status().into_iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(codes[2], ("c.txt".into(), "MM".into()));
        assert_eq!(codes[0], ("a.txt".into(), "M ".into()));
        assert_eq!(codes[1], ("b.txt".into(), "MM".into()));
    }

    #[test]
    fn names_that_look_like_options_are_ordinary_names() {
        let names = ["-", "--", "-A", "-u x.txt", "--force", "--all", "-d/-f"];
        let repo = Repo::new();
        repo.write("other.txt", "1\n");
        names.iter().for_each(|rel| repo.write(rel, "1\n"));
        repo.commit();
        names.iter().for_each(|rel| repo.write(rel, "2\n"));
        repo.write("other.txt", "2\n");
        for rel in names {
            let shown = StdGit::new().diff(repo.path(), Some(rel)).unwrap();
            assert_eq!(shown.matches("diff --git").count(), 1, "{rel}: {shown}");
            let only = format!("M {rel} ");
            repo.stage(rel).unwrap();
            assert_eq!(repo.staged_names(), only);
            repo.unstage(rel).unwrap();
            assert_eq!(repo.staged_names(), "");
            repo.stage_patch(rel).unwrap();
            assert_eq!(repo.staged_names(), only);
            repo.unstage(rel).unwrap();
        }
        for rel in ["../x", "-d/../-A", "./-A", "-d\\-f", "..", "."] {
            assert!(repo.stage(rel).is_err(), "{rel}");
            assert!(repo.unstage(rel).is_err(), "{rel}");
            let patch = format!("diff --git a/{rel} b/{rel}\n@@ -1 +1 @@\n-1\n+2\n");
            let digest = source_sha256(b"2\n");
            let refused = repo
                .stage_shown(rel, &patch, &digest, "100644 1")
                .unwrap_err();
            assert!(refused.contains("專案內"), "{rel}: {refused}");
        }
        assert_eq!(repo.staged_names(), "");

        let repo = Repo::conflict(&[("-A", OURS, THEIRS), ("b.txt", OURS, THEIRS)]);
        assert_eq!(repo.file("-A").ours, "ours\n");
        repo.write("-A", "done\n");
        let write = StdGitWrite::new();
        let save = write.conflict_save(repo.path(), "-A", GitWriteApproval::granted());
        save.unwrap();
        repo.confirm("b.txt").unwrap();
    }

    #[test]
    fn the_diff_has_the_same_form_with_every_setting() {
        let before = "/**\n * a\n */\na();\n\n/**\n * c\n */\nc() {\n    3\n}\n\n".repeat(4);
        let after = before.replacen(
            "/**\n * c",
            "/**\n * b\n */\nfn b() {\n    3\n}\n\n/**\n * c",
            2,
        );
        let make = |settings: &[(&str, &str)]| {
            let repo = Repo::new();
            repo.write(".gitattributes", "*.rs diff=own\n");
            repo.write("src/a.rs", &before);
            repo.commit();
            for (key, value) in settings {
                repo.git(&["config", key, value]);
            }
            repo.write("src/a.rs", &after);
            // A project can be a folder of the repository too.
            let below = repo.0.join("src");
            let below = StdGit::new().diff(below.to_str().unwrap(), Some("a.rs"));
            let shown = StdGit::new().diff(repo.path(), Some("src/a.rs")).unwrap();
            assert_eq!(below.unwrap(), shown, "{settings:?}");
            shown
        };
        let expected = make(&[]);
        assert!(expected.contains("@@ -") && expected.contains("+fn b"));
        for setting in [
            ("diff.context", "0"),
            ("diff.interHunkContext", "30"),
            ("diff.algorithm", "patience"),
            ("diff.own.algorithm", "histogram"),
            ("diff.indentHeuristic", "false"),
            ("diff.noprefix", "true"),
            ("diff.mnemonicPrefix", "true"),
            ("diff.external", "false"),
            ("diff.own.command", "false"),
            ("diff.own.textconv", "sed s/3/9/"),
            ("diff.relative", "true"),
            ("diff.suppressBlankEmpty", "true"),
            ("diff.wsErrorHighlight", "all"),
            ("diff.colorMoved", "zebra"),
            ("color.ui", "always"),
            ("color.diff", "always"),
        ] {
            assert_eq!(make(&[setting]), expected, "{setting:?}");
        }
    }

    #[test]
    fn reading_leaves_the_index_as_it_is() {
        let repo = Repo::new();
        for rel in ["a.txt", "b.txt", "c 檔.txt"] {
            repo.write(rel, "1\n");
        }
        repo.commit();
        repo.write("b.txt", "2\n");
        let outdate = |seconds| {
            for rel in ["a.txt", "b.txt", "c 檔.txt"] {
                let file = fs::File::options().write(true).open(repo.0.join(rel));
                let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
                file.unwrap().set_modified(time).unwrap();
            }
        };
        outdate(1_000_000_000);
        let before = repo.index_bytes();
        let git = StdGit::new();
        let codes: Vec<_> = repo.status().into_iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(codes, [("b.txt".to_string(), " M".to_string())]);
        let all = git.diff(repo.path(), None).unwrap();
        assert!(all.starts_with("diff --git a/b.txt b/b.txt\n"), "{all}");
        assert_eq!(all.matches("diff --git").count(), 1, "{all}");
        assert_eq!(git.diff(repo.path(), Some("b.txt")).unwrap(), all);
        assert_eq!(git.diff(repo.path(), Some("a.txt")).unwrap(), "");
        git.conflicts(repo.path()).unwrap();
        git.settings(repo.path()).unwrap();
        git.stashes(repo.path()).unwrap();
        repo.entry("b.txt");
        assert!(crate::StdGitIndexCommit::new()
            .inspect_index(repo.path())
            .is_err());
        assert!(repo.index_bytes() == before, "reading wrote the index");
        // With somebody else's lock reading goes on, and the lock stays.
        repo.write(".git/index.lock", "");
        assert_eq!(repo.status().len(), 1);
        assert_eq!(git.diff(repo.path(), None).unwrap(), all);
        fs::remove_file(repo.0.join(".git/index.lock")).unwrap();
        // The times were outdated: git itself writes the index now.
        repo.git(&["status"]);
        assert!(repo.index_bytes() != before);
    }

    #[test]
    fn a_changed_mode_is_in_the_diff() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.git(&["config", "core.fileMode", "true"]);
        repo.commit();
        repo.git(&["update-index", "--chmod=+x", "a.txt"]);
        let shown = StdGit::new().diff(repo.path(), None).unwrap();
        assert!(
            shown.contains("old mode 100755\nnew mode 100644\n"),
            "{shown}"
        );
    }

    #[test]
    fn a_folder_in_the_place_of_a_file_is_not_changed_with_it() {
        let repo = Repo::new();
        repo.write("f", "1\n");
        repo.write("g/x", "1\n");
        repo.commit();
        fs::remove_file(repo.0.join("f")).unwrap();
        repo.write("f/a", "new\n");
        // Only the removed file is staged, not the folder.
        repo.stage("f").unwrap();
        assert_eq!(repo.staged_names(), "D f ");
        repo.unstage("f").unwrap();
        assert_eq!(repo.staged_names(), "");
        repo.git(&["add", "-A"]);
        assert_eq!(repo.staged_names(), "D f A f/a ");
        // The index cannot hold both, so the files of the folder are named.
        let before = repo.index_bytes();
        let error = repo.unstage("f").unwrap_err();
        assert!(error.contains("同名") && error.contains("f/a"), "{error}");
        assert!(repo.index_bytes() == before);
        repo.unstage("f/a").unwrap();
        assert_eq!(repo.staged_names(), "D f ");
        repo.unstage("f").unwrap();
        assert_eq!(repo.staged_names(), "");

        // The other way round: a file in the place of a folder.
        fs::remove_dir_all(repo.0.join("g")).unwrap();
        repo.write("g", "new\n");
        repo.git(&["add", "-A", "g"]);
        assert_eq!(repo.staged_names(), "A g D g/x ");
        let error = repo.unstage("g/x").unwrap_err();
        assert!(error.contains("同名") && error.contains(" g"), "{error}");
        repo.unstage("g").unwrap();
        assert_eq!(repo.staged_names(), "D g/x ");
        repo.unstage("g/x").unwrap();
        assert_eq!(repo.staged_names(), "");
    }

    #[test]
    fn a_rename_into_a_folder_of_the_former_name_is_unstaged_whole() {
        let repo = Repo::new();
        repo.write("f", same(&[]));
        repo.write("keep", "1\n");
        repo.commit();
        fs::rename(repo.0.join("f"), repo.0.join("moved")).unwrap();
        repo.write("f/a", same(&[]));
        fs::remove_file(repo.0.join("moved")).unwrap();
        repo.write("keep", "2\n");
        repo.git(&["add", "-A"]);
        assert_eq!(
            repo.status()[0],
            ("f/a".into(), "R ".into(), Some("f".into()))
        );
        repo.unstage("f/a").unwrap();
        assert_eq!(repo.staged_names(), "M keep ");

        // And back out of it.
        let repo = Repo::new();
        repo.write("f/a", same(&[]));
        repo.commit();
        fs::remove_dir_all(repo.0.join("f")).unwrap();
        repo.write("f", same(&[]));
        repo.git(&["add", "-A"]);
        assert_eq!(
            repo.status()[0],
            ("f".into(), "R ".into(), Some("f/a".into()))
        );
        repo.unstage("f").unwrap();
        assert_eq!(repo.staged_names(), "");
    }

    #[test]
    fn a_missing_file_is_named_in_the_language_of_the_user() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.commit();
        repo.write("a.txt", "2\n");
        let rel = "no such.txt";
        let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
        let patch = patch.replace("a.txt", rel);
        let digest = source_sha256(b"2\n");
        for error in [
            repo.stage(rel),
            repo.unstage(rel),
            repo.stage_shown(rel, &patch, &digest, &repo.entry("a.txt")),
        ] {
            let error = error.unwrap_err();
            assert!(error.contains(&format!("找不到 {rel}")), "{error}");
        }
    }

    #[test]
    fn a_lock_of_another_program_and_an_operation_are_named() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.commit();
        repo.write("a.txt", "2\n");
        repo.git(&["add", "a.txt"]);
        repo.write("a.txt", "3\n");
        let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
        let write = StdGitWrite::new();
        let run = || {
            let all = [
                repo.stage("a.txt"),
                repo.unstage("a.txt"),
                repo.stage_shown(
                    "a.txt",
                    &patch,
                    &source_sha256(b"3\n"),
                    &repo.entry("a.txt"),
                ),
                write
                    .stage_all(repo.path(), GitWriteApproval::granted())
                    .map_err(|e| e.to_string()),
                write
                    .unstage_all(repo.path(), GitWriteApproval::granted())
                    .map_err(|e| e.to_string()),
            ];
            all.map(Result::unwrap_err)
        };
        let before = repo.index_bytes();
        repo.write(".git/index.lock", "theirs");
        for error in run() {
            assert!(error.contains("另一個 Git 程式正在使用"), "{error}");
        }
        let lock = repo.0.join(".git/index.lock");
        assert_eq!(fs::read(&lock).unwrap(), b"theirs", "the lock is not ours");
        fs::remove_file(lock).unwrap();
        repo.write(".git/MERGE_HEAD", repo.git(&["rev-parse", "HEAD"]));
        for error in run() {
            assert!(error.contains("操作正在進行"), "{error}");
            assert!(error.contains("OPERATION_IN_PROGRESS"), "{error}");
        }
        assert!(repo.index_bytes() == before);
    }

    #[test]
    fn a_hunk_is_staged_in_another_worktree_and_with_a_split_index() {
        let repo = Repo::new();
        repo.write("a.txt", "1\n");
        repo.write("b.txt", "1\n");
        repo.commit();
        let second = Repo(repo.0.with_extension("hunk"));
        repo.git(&["worktree", "add", "-q", second.path(), "-b", "second"]);
        repo.git(&["config", "core.splitIndex", "true"]);
        for place in [&second, &repo] {
            place.git(&["update-index", "--split-index"]);
            place.write("a.txt", "2\n");
            place.stage_patch("a.txt").unwrap();
            assert_eq!(place.staged_names(), "M a.txt ");
            assert_eq!(place.git(&["show", ":a.txt"]), "2\n");
            place.unstage("a.txt").unwrap();
            assert_eq!(place.staged_names(), "");
        }
    }
}
