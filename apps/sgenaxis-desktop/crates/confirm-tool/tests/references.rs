//! 01-31: which files a workflow refers to directly. What is not understood is unclear.
use eluslot_confirm_tool::folders::{Folders, BUILT_IN};
use eluslot_confirm_tool::references::{direct, Direct, Paths};

const FILES: [&str; 19] = [
    // A name that is an option as well.
    "-c",
    ".github/workflows/called.yml",
    ".github/actions/own/action.yml",
    "apps/shop/Cargo.toml",
    "apps/shop/package.json",
    "apps/shop/ui/a.test.cjs",
    "scripts/check.py",
    "scripts/run.ps1",
    "scripts/run.sh",
    "tests/test_a.py",
    "tests/test_b.py",
    "tools/board/more.py",
    "docs/board.json",
    "package.json",
    "Cargo.toml",
    "setup.py",
    "Makefile",
    "文件/說明.md",
    "with blank/x.py",
];

fn of(text: &str) -> Direct {
    direct(text, &Paths::new(FILES.into_iter()))
}

fn paths(found: &Direct) -> Vec<&str> {
    let mut paths: Vec<&str> = found.paths.iter().map(|(_, path)| &**path).collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// The step is the last thing in the job; its first line is line 5.
fn step(system: &str, step: &str) -> Direct {
    let step = step.replace('\n', "\n        ");
    of(&format!(
        "jobs:\n  a:\n    runs-on: {system}-latest\n    steps:\n      - {step}\n"
    ))
}

fn script(system: &str, line: &str) -> Direct {
    step(system, &format!("run: |\n  {}", line.replace('\n', "\n  ")))
}

fn assert_refers(found: &Direct, to: &[&str], case: &str) {
    assert!(found.unclear.is_empty(), "{case}: {found:?}");
    assert_eq!(paths(found), to, "{case}");
}

#[test]
fn s_p3_01_31_what_the_lines_start_or_name() {
    for (line, to) in [
        ("python scripts/check.py", vec!["scripts/check.py"]),
        (
            "python -I scripts/check.py --more x",
            vec!["scripts/check.py"],
        ),
        (
            "python -I ./scripts/../scripts/check.py",
            vec!["scripts/check.py"],
        ),
        ("python3 SCRIPTS/Check.py", vec!["scripts/check.py"]),
        ("python setup.py", vec!["setup.py"]),
        (
            "python scripts/check.py --out docs/board.json",
            vec!["docs/board.json", "scripts/check.py"],
        ),
        (
            "python scripts/check.py --in=docs/board.json",
            vec!["docs/board.json", "scripts/check.py"],
        ),
        ("python -m unittest discover -s tests -v", vec!["tests"]),
        (
            "python -m unittest discover -s tests -p 'test_*.py'",
            vec!["tests"],
        ),
        (
            "python -m pytest -q tests/test_a.py tests/test_b.py",
            vec!["tests/test_a.py", "tests/test_b.py"],
        ),
        (
            "python -m pytest -q -o pythonpath=. tests/test_a.py",
            vec!["tests/test_a.py"],
        ),
        ("python -m pip install pytest==8.3.4", vec![]),
        ("python --version", vec![]),
        ("cargo test --locked", vec!["Cargo.toml"]),
        (
            "cargo test --manifest-path apps/shop/Cargo.toml",
            vec!["apps/shop/Cargo.toml"],
        ),
        ("npm ci", vec!["package.json"]),
        ("echo done", vec![]),
        ("echo docs/board.json", vec!["docs/board.json"]),
        ("echo docs/*.json", vec!["docs"]),
        ("echo *.json", vec![""]),
        ("# python docs/board.json", vec![]),
    ] {
        for system in ["windows", "ubuntu"] {
            assert_refers(&script(system, line), &to, line);
        }
    }
    for (line, to) in [
        ("bash scripts/run.sh", vec!["scripts/run.sh"]),
        ("scripts/run.sh a b", vec!["scripts/run.sh"]),
        ("source scripts/run.sh", vec!["scripts/run.sh"]),
        (
            "set -e; python scripts/check.py && python setup.py",
            vec!["scripts/check.py", "setup.py"],
        ),
        ("python setup.py & echo x", vec!["setup.py"]),
        (
            "PYTEST_DISABLE_PLUGIN_AUTOLOAD=1 python scripts/check.py",
            vec!["scripts/check.py"],
        ),
        (
            "python scripts/check.py \\\n  docs/board.json",
            vec!["docs/board.json", "scripts/check.py"],
        ),
        (
            "if [ -f setup.py ]; then python setup.py; fi",
            vec!["setup.py"],
        ),
        ("python 'with blank/x.py'", vec!["with blank/x.py"]),
    ] {
        let found = script("ubuntu", line);
        if line.contains("blank") {
            // The name is found as a whole only where it is started.
            assert!(paths(&found).contains(&"with blank/x.py"), "{found:?}");
        } else {
            assert_refers(&found, &to, line);
        }
    }
    for (line, to) in [
        ("./scripts/run.ps1", vec!["scripts/run.ps1"]),
        (".\\scripts\\run.ps1 -Strict", vec!["scripts/run.ps1"]),
        ("& ./scripts/run.ps1", vec!["scripts/run.ps1"]),
        (
            "pwsh -NoProfile -File scripts/run.ps1",
            vec!["scripts/run.ps1"],
        ),
        (
            "python scripts/check.py; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }",
            vec!["scripts/check.py"],
        ),
        ("$normal = 'docs/board.json'", vec!["docs/board.json"]),
        (
            "if (-not (Test-Path setup.py)) { throw 'none' }",
            vec!["setup.py"],
        ),
    ] {
        assert_refers(&script("windows", line), &to, line);
    }
}

#[test]
fn s_p3_01_31_what_cannot_be_told() {
    for line in [
        "make",
        "curl https://example.com/x",
        "python",
        "python -",
        "python -c 'x'",
        "python -m more",
        "python -m pytest",
        "python -m pytest -p plugin tests/test_a.py",
        "python -m unittest",
        "python scripts/gone.py",
        "python ../scripts/check.py",
        "python /scripts/check.py",
        "python C:/scripts/check.py",
        "python ~/check.py",
        "python $FILE",
        "python scripts/$FILE",
        "python ${{ github.event.inputs.file }}",
        "python scripts/check.py docs/gone/x.json",
        "pip install -r requirements.txt",
        "pip install -e .",
        "pip install ./apps/shop",
        "npm run more",
        "npx more",
        "node -e x",
        "node --require ./apps/shop/x.js --test",
        "cargo --config x test",
        "cargo more",
        "cargo test --config x",
        "cargo test --manifest-path",
        "cargo test --manifest-path docs/gone.toml",
        "cargo test --manifest-path=Cargo.toml",
        "python 'scripts/check.py",
        "echo x >> $GITHUB_PATH",
        "echo 'PYTHONPATH=docs' >> $GITHUB_ENV",
        "echo \"$(python setup.py)\"",
        "eval python setup.py",
    ] {
        for system in ["windows", "ubuntu"] {
            let found = script(system, line);
            assert!(!found.unclear.is_empty(), "{system}: {line}: {found:?}");
        }
    }
    for line in [
        "$FILE",
        "echo `python setup.py`",
        "cat <<END",
        "pyth\\on setup.py",
        "PYTHONPATH=docs python scripts/check.py",
        "export PATH=docs",
        "f() { python setup.py; }",
        "bash -c x",
        "bash",
        "source",
        "gone.sh",
    ] {
        let found = script("ubuntu", line);
        assert!(!found.unclear.is_empty(), "{line}: {found:?}");
    }
    for line in [
        "& $file",
        "echo \"$(python setup.py)\"",
        "echo \"$($x.Run('y'))\"",
        "& 'scripts/gone.ps1'",
        "iex 'x'",
        "Invoke-Expression x",
        "Start-Process python",
        "$env:PYTHONPATH = 'docs'",
        "$env:Path = 'docs'",
        "[IO.File]::ReadAllText('x')",
        "$x.Run('y')",
        "python setup.py `",
        "function f { python setup.py }",
        "pwsh -Command x",
        "pwsh -EncodedCommand x",
        "@'",
    ] {
        let found = script("windows", line);
        assert!(!found.unclear.is_empty(), "{line}: {found:?}");
    }
    // A system without a known shell, and a shell of its own.
    assert!(!script("${{ matrix.os }}", "echo x").unclear.is_empty());
    for shell in ["cmd", "python", "bash {0}"] {
        let found = step("ubuntu", &format!("run: echo x\nshell: {shell}"));
        assert!(!found.unclear.is_empty(), "{shell}");
    }
}

#[test]
fn s_p3_01_31_the_folder_of_a_step_counts() {
    let run = "run: cargo test\nworking-directory: apps/shop";
    assert_refers(&step("ubuntu", run), &["apps/shop/Cargo.toml"], run);
    let run = "run: python ../../scripts/check.py\nworking-directory: ./apps/shop/";
    assert_refers(&step("ubuntu", run), &["scripts/check.py"], run);
    let run = "run: node --test ui/*.cjs\nworking-directory: apps/shop";
    assert_refers(&step("ubuntu", run), &["apps/shop/ui"], run);
    // Modules are looked for in the folder of the step.
    let run = "run: python -m pytest -o pythonpath=. a.py\nworking-directory: docs";
    assert!(paths(&step("ubuntu", run)).contains(&"docs"));
    let run = "run: echo *.json\nworking-directory: apps/shop";
    assert_refers(&step("ubuntu", run), &["apps/shop"], run);
    for folder in ["${{ github.workspace }}", "..", "/x"] {
        let found = step(
            "ubuntu",
            &format!("run: echo x\nworking-directory: {folder}"),
        );
        assert!(!found.unclear.is_empty(), "{folder}");
    }
    let all = "defaults:\n  run:\n    working-directory: apps/shop\n    shell: bash\njobs:
  a:
    runs-on: windows-latest
    steps:
      - run: cargo test
      - run: cargo test
        working-directory: .
";
    assert_refers(&of(all), &["Cargo.toml", "apps/shop/Cargo.toml"], all);
}

#[test]
fn s_p3_01_31_variables_settings_and_actions() {
    let env = |value: &str| format!("run: echo x\nenv:\n  BOARD_PATH: {value}");
    assert_refers(
        &step("ubuntu", &env("docs/board.json")),
        &["docs/board.json"],
        "env",
    );
    assert_refers(
        &step("ubuntu", &env("\"docs/board.json\"")),
        &["docs/board.json"],
        "env",
    );
    assert_refers(&step("ubuntu", &env("${{ secrets.ONE }}")), &[], "env");
    let named = env("${{ github.event.x == '' && 'docs/board.json' }}");
    assert!(paths(&step("ubuntu", &named)).contains(&"docs/board.json"));
    for value in [
        "${{ env.OTHER }}",
        "${{ needs.a.outputs.b }}",
        "${{ fromJSON('x') }}",
    ] {
        let found = step("ubuntu", &env(value));
        assert!(!found.unclear.is_empty(), "{value}");
    }
    for name in [
        "PYTHONPATH",
        "PATH",
        "NODE_OPTIONS",
        "BASH_ENV",
        "RUSTC_WRAPPER",
    ] {
        let text = format!("run: echo x\nenv:\n  {name}: x");
        assert!(!step("ubuntu", &text).unclear.is_empty(), "{name}");
        let text = format!("env:\n  {name}: x\njobs:\n  a:\n    runs-on: ubuntu-latest\n");
        assert!(!of(&text).unclear.is_empty(), "{name}");
    }
    let checkout = "uses: actions/checkout@v4";
    assert_refers(&step("ubuntu", checkout), &[], checkout);
    let known = "uses: actions/checkout@v4\nwith:\n  fetch-depth: 0";
    assert_refers(&step("ubuntu", known), &[], known);
    let own = "uses: ./.github/actions/own";
    assert_refers(&step("ubuntu", own), &[".github/actions/own"], own);
    for action in [
        "someone/else@v1",
        "actions/checkout",
        "actions/checkout@",
        "actions/checkout@${{ github.ref }}",
        "actions/checkout/more@v4",
        "docker://x",
        "./.github/actions/gone",
        "actions/checkout@v4\nwith:\n  ref: main",
        "actions/checkout@v4\nwith:\n  repository: a/b",
        "actions/setup-python@v5\nwith:\n  python-version-file: setup.py",
    ] {
        let found = step("ubuntu", &format!("uses: {action}"));
        assert!(!found.unclear.is_empty(), "{action}");
    }
    let called = of("jobs:\n  a:\n    uses: ./.github/workflows/called.yml\n");
    assert_refers(&called, &[".github/workflows/called.yml"], "called");
    assert_eq!(called.workflows.len(), 1);
    for other in [
        "a/b/.github/workflows/called.yml@v1",
        "./.github/workflows/gone.yml",
        "./scripts/check.py",
    ] {
        let found = of(&format!("jobs:\n  a:\n    uses: {other}\n"));
        assert!(
            !found.unclear.is_empty() && found.workflows.is_empty(),
            "{other}"
        );
    }
}

/// Comments, quotes and lines that go on: what is run must not be taken for something else.
#[test]
fn s_p3_01_31_lines_are_read_as_the_shells_do() {
    let both = ["scripts/check.py", "setup.py"];
    for (line, to) in [
        // A comment does not go on, whatever it ends with.
        ("# x \\\npython setup.py", &both[1..]),
        ("echo x # y \\\npython setup.py", &both[1..]),
        ("echo x;# don't \\\npython setup.py", &both[1..]),
        ("echo x \\\n# y \\\npython setup.py", &both[1..]),
        (
            "python scripts/check.py \\\n  x\npython setup.py",
            &both[..],
        ),
        ("echo '#'; python setup.py", &both[1..]),
        ("echo \"#\"; python setup.py", &both[1..]),
        ("python setup.py\r\necho x", &both[1..]),
    ] {
        assert_refers(&script("ubuntu", line), to, line);
    }
    for (line, to) in [
        ("# x \\\npython setup.py", &both[1..]),
        ("# x `\npython setup.py", &both[1..]),
        ("$normal = python setup.py", &both[1..]),
        ("exit 1", &[]),
        ("throw 'x'", &[]),
    ] {
        assert_refers(&script("windows", line), to, line);
    }
    // The text ends before the line does, so nobody has looked at it.
    let found = step("ubuntu", "run: make \\");
    assert!(!found.unclear.is_empty(), "{found:?}");
    // Unclear as a path, but the quote ends there and the command behind it is seen.
    let found = script("ubuntu", "echo 'a\\'; python setup.py");
    assert_eq!(paths(&found), ["setup.py"]);
    for line in [
        "echo x \\\\\npython setup.py",
        "echo 'x \\\npython setup.py",
        "echo \"x \\\npython setup.py\"",
        "echo 'a\nb'",
        "cat <<\npython setup.py",
        "cat <\\\n<END",
        "cat <<-END",
        "cat <<",
        "<<",
        "python setup.py <<END",
        // Forms that nobody needs here are not looked at any closer.
        "echo a#b",
        "echo 2>&1#x; python docs/board.json",
        "echo >&2#x; python docs/board.json",
        "echo 2>&1; echo >&3",
        "echo x > setup.py",
        "echo x >> setup.py",
        "echo x &> /dev/null",
        "echo x |& python setup.py",
        "echo {a,b}",
        "make>&2",
        "make>&1",
        "echo '2'>&1",
        "echo 'HEAD_REF=apps/x\\nPATH=docs' >> $GITHUB_ENV",
        "node --test *",
        "node --test -c",
        "echo HEAD_REF=x >> '$GITHUB_ENV'",
        "echo HEAD_REF=x 2>> $GITHUB_ENV",
        "echo HEAD_REF=x >> setup.py",
        ">> $GITHUB_ENV",
        "scripts/run.sh HEAD_REF=x >> $GITHUB_ENV",
        "echo 'HEAD_REF=x\\nPATH=docs' >> $GITHUB_ENV",
        "export HEAD_REF=1 true",
        "'if' true",
        "echo \"`true`\"",
        "echo \"a\\\"; true \"b\"",
        "echo \"${HEAD_REF@P}\"",
        "echo '${{ github.sha }}'",
        "# ${{ github.sha }}",
        "cargo test -p $HEAD_REF",
        "python -m unittest discover -s tests -p $HEAD_REF",
        "python -m pytest -c tests/test_a.py",
        "python tests/*.py",
        "bash scripts/*.sh",
        "scripts/*.sh",
        "./",
        "scripts/run.sh/",
        "scripts/.",
        "echo HEAD_REF=x > $GITHUB_ENV",
        "echo HEAD_REF=x y >> $GITHUB_ENV",
        "echo -e 'HEAD_REF=x\nPATH=docs' >> $GITHUB_ENV",
        "echo \"HEAD_REF=$PR_TITLE\" >> $GITHUB_ENV",
        "python setup.py $GITHUB_PATH",
        "A=1",
        "A=1 python setup.py",
        "HEAD_REF+=x",
        "'HEAD_REF'=x",
        "export HEAD_REF=1 PATH=docs",
        "set -k",
        "set -a",
        "[ -v 'a[$x]' ]",
        "[ $HEAD_REF ]",
        "[ -f $HEAD_REF ]",
        "[ \"$A\" \"$B\" ]",
        "[[ a = a ]]",
        "test -f setup.py",
        "cargo test $HEAD_REF",
        "cargo test --target-dir docs",
        "python -X a setup.py",
        "python -m pytest -p x tests/test_a.py",
        "python -m pytest -o pythonpath=.. tests/test_a.py",
        "pip install x.whl",
        "pip install x==1.zip",
        "node *",
        "@setup.py",
        "echo ~",
        "echo '##[add-path]docs'",
        "cat <<< x",
        "{#x; make",
        "echo ${x:-\"}\"} ; make",
        "echo ${x#y}${z/'}'/}",
        "echo ${x:-$y}",
        "echo\u{a0}# x; make",
        "echo x\u{3000}y",
        "try echo x",
        "write-host x",
        "return-x",
        "echo $NAME=x >> $GITHUB_ENV",
        "echo $NAME >> $GITHUB_ENV",
        "echo ::add-path::docs",
    ] {
        let found = script("ubuntu", line);
        assert!(!found.unclear.is_empty(), "{line}: {found:?}");
    }
    for line in [
        "echo x `\npython setup.py",
        "<# x #> make",
        "<#\nx\n#> make",
        "<#\npython setup.py",
        "return python setup.py",
        "return make",
        "echo \"a`\"; make\"",
        "echo \"x`n\"",
        "'x' python setup.py",
        "$normal 'x'",
        "echo $function:make",
        "$global:normal = 'x'",
        "if ('a' -replace 'b') { }",
        "echo 'x\u{2019}; python docs/board.json # '",
        "echo '${{ github.sha }}'",
        "# ${{ github.sha }}",
        "python set?p.py",
        "& ./",
        "scripts\\run.ps1\\",
        "scripts/..",
        // Every way to set a variable that is not one of a few.
        "$env:PYTHONPATH=\"$PWD\"",
        "$env:PATH='x;'+$env:PATH",
        "$env:PATH = 'x'",
        "${env:X}=\"x\"",
        "${env:HEAD_REF} = 'x'",
        "$normal,$env:PATH = 'x','y'",
        "$a = 'x'",
        "$LASTEXITCODE = 0",
        "$env:X='x'",
        "$normal='x'",
        "[string]$normal = 'x'",
        "$normal = $env:PR_TITLE",
        "'HEAD_REF=x','PATH=y' >> $env:GITHUB_ENV",
        "'HEAD_REF=x' > $env:GITHUB_ENV",
        "'HEAD_REF=x' >> $env:GITHUB_PATH",
        "\"HEAD_REF=$env:PR_TITLE\" >> $env:GITHUB_ENV",
        "echo HEAD_REF=x >> $env:GITHUB_ENV",
        "set-variable normal x",
        "echo x -OutVariable normal",
        "$normal | ForEach-Object Delete",
        "$normal | ForEach-Object { make }",
        "$normal | Where-Object { (make) }",
        "if (make) { }",
        "if (1) { make }",
        "if (1) { } else { make }",
        "(make).Path",
        "(Resolve-Path setup.py).Delete",
        "python setup.py 2>&1",
        "python setup.py & make",
        "python setup.py && make",
        "echo a,b",
        "echo @normal",
        "echo 'a'b",
        "echo a'b'",
        "echo 'a''b'",
        "echo \"$normal[0]\"; $normal[0]",
        "echo a#b",
        "& python setup.py",
        "if (1) { echo x",
        "echo x }",
        "throw make",
        "exit make",
        "$x=make",
        "$x += make",
        "$x.y=make",
        "7z x",
        "fi make",
        "python --% x",
        "echo --% x",
        "echo \u{201c}a # b\u{201d}; make",
        "echo x \u{2013}y",
        "#Requires -Modules x",
        "echo @\"\nx\n\"@",
        "test x",
        "\"$name=x\" >> $env:GITHUB_ENV",
        "$name >> $env:GITHUB_ENV",
    ] {
        let found = script("windows", line);
        assert!(!found.unclear.is_empty(), "{line}: {found:?}");
    }
}

/// YAML has many ways to write the same; only the usual ones are taken.
#[test]
fn s_p3_01_31_other_forms_of_yaml_are_unclear() {
    let good = "jobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo x\n";
    assert_eq!(of(good), Direct::default());
    assert_eq!(of(&good.replace('\n', "\r\n")), Direct::default());
    for (from, to) in [
        (
            "- run: echo x",
            "- run: echo x\n        env:\n          A: &a x",
        ),
        (
            "- run: echo x",
            "- run: echo x\n        working-directory: \"a\\x2fb\"",
        ),
        ("- run: echo x", "- run: >\n          echo x"),
        ("- run: echo x", "- run: |\n\n          echo x"),
        ("- run: echo x", "- \"run\": echo x"),
        ("- run: echo x", "- run: &a echo x"),
        ("- run: echo x", "- run: *a"),
        ("- run: echo x", "- run: !!str echo x"),
        ("- run: echo x", "- { run: echo x }"),
        ("- run: echo x", "- run: \"echo \\x41\""),
        ("- run: echo x", "- run: echo x\n          more"),
        ("- run: echo x", "- run: echo x\n        run: echo y"),
        ("- run: echo x", "- run: echo x\n        more: y"),
        ("- run: echo x", "- <<: x"),
        ("- run: echo x", "- - run: echo x"),
        ("- run: echo x", "- x"),
        ("    steps:", "    container: x\n    steps:"),
        ("    steps:", "    services: x\n    steps:"),
        ("jobs:", "more: x\njobs:"),
        ("jobs:", "---\njobs:"),
        ("jobs:", "%YAML 1.2\njobs:"),
        ("jobs:", "x:"),
        ("  a:", "\ta:"),
        ("echo x", "echo x\u{2028}y"),
    ] {
        let text = good.replace(from, to);
        assert!(!of(&text).unclear.is_empty(), "{text}");
    }
    for text in [
        "",
        "- a",
        "jobs: x",
        "jobs:\n  a: x",
        "jobs:\n  a:\n    steps: x",
    ] {
        assert!(!of(text).unclear.is_empty(), "{text}");
    }
}

/// The workflows of this repository that its gates go by, as they are. One file that they
/// refer to lies outside of the folders: the Owner decides about it before the tool is used.
#[test]
fn s_p3_01_31_the_workflows_of_this_repository() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let folders = Folders::parse(BUILT_IN).unwrap();
    let folders = folders.of("roy791202/AIAD").unwrap();
    for folder in folders {
        assert!(root.join(folder).is_dir(), "{folder}");
    }
    let listed = std::process::Command::new("git")
        .args(["-c", "core.quotepath=off", "ls-files"])
        .current_dir(&root)
        .output()
        .unwrap();
    let listed = String::from_utf8(listed.stdout).unwrap();
    let all = Paths::new(listed.lines());
    let mut outside = Vec::new();
    // All that they refer to, so that nothing is left out or read into them.
    let app = "apps/sgenaxis-desktop";
    let of_app = |path: &str| format!("{app}/{path}");
    let tests = [
        "test_added_test_disables",
        "test_ai_hooks",
        "test_ci_main_push",
        "test_pd_live_cli_smoke_01",
        "test_pd_m2_e2e_loop_01",
        "test_pd_mcp_live_smoke_01",
        "test_pd_rel_02_wix",
        "test_pd_release_rec_01",
    ];
    let mut of_rust = vec![
        of_app("Cargo.toml"),
        of_app("src-tauri/Cargo.toml"),
        "scripts/prepare_packaging_test_fixture.py".to_owned(),
        "tests".to_owned(),
    ];
    of_rust.extend(tests.map(|name| format!("tests/{name}.py")));
    for (name, expected) in [
        (
            "ai-dev-guard.yml",
            vec![
                ".github/ai-dev-guard/guard.ps1".to_owned(),
                of_app("package-lock.json"),
                of_app("package.json"),
                of_app("ui"),
                "docs/board.json".to_owned(),
            ],
        ),
        ("pr-gate.yml", vec!["scripts/pd_ci_pr_gate.py".to_owned()]),
        ("rust-gate.yml", of_rust),
    ] {
        let text = std::fs::read_to_string(root.join(".github/workflows").join(name)).unwrap();
        let found = direct(&text, &all);
        assert!(found.unclear.is_empty(), "{name}: {:?}", found.unclear);
        assert_eq!(paths(&found), expected, "{name}");
        for path in paths(&found) {
            let is_in = |folder: &String| path == folder || path.starts_with(&format!("{folder}/"));
            if !path.starts_with("apps/") && !folders.iter().any(is_in) {
                outside.push(format!("{name}: {path}"));
            }
        }
    }
    assert_eq!(outside, ["ai-dev-guard.yml: docs/board.json"]);
}
