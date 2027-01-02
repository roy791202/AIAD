//! PD-GIT-PAGE-BUTTONS-01: the diff of the Git page with the variables that change a diff.
//! Alone in its program, because the variables are those of the whole process.

use std::process::Command;

use eluslot_adapters::StdGit;
use eluslot_ports::GitPort;

#[test]
fn variables_of_the_user_do_not_change_the_diff() {
    let folder = std::env::temp_dir().join(format!("eluslot-git-env-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        let done = command.arg("-C").arg(&folder).args(args).output().unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    };
    let text = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
    std::fs::write(folder.join("a.txt"), text).unwrap();
    git(&["init", "-q"]);
    git(&["-c", "core.autocrlf=false", "add", "a.txt"]);
    std::fs::write(folder.join("a.txt"), text.replace('5', "five")).unwrap();
    let show = || StdGit::new().diff(folder.to_str().unwrap(), Some("a.txt"));
    let expected = show().unwrap();
    assert!(expected.contains("@@ -2,7 +2,7 @@"), "{expected}");
    std::env::set_var("GIT_DIFF_OPTS", "-u0");
    std::env::set_var("GIT_EXTERNAL_DIFF", "false");
    let shown = show();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(shown.unwrap(), expected);
}
