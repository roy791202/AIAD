//! 01-31: which files a workflow refers to directly. What is not understood is unclear, and
//! only the forms of the three required workflows are understood.
use eluslot_confirm_tool::folders::{Folders, BUILT_IN};
use eluslot_confirm_tool::references::{direct, Direct, Paths};
use eluslot_confirm_tool::shapes::{
    Shell, ACTIONS, APP, CONDITION, HOST, OF_JOB, OF_RUN, OF_USES, OF_WORKFLOW, ROOT, SHAPES,
    SYSTEMS, VARIABLES,
};
use std::path::{Path, PathBuf};

const FILES: [&str; 28] = [
    // Names that are options as well.
    "-c",
    "-c.py",
    ".github/ai-dev-guard/guard.ps1",
    ".github/workflows/called.yml",
    ".github/actions/own/action.yml",
    "apps/sgenaxis-desktop/Cargo.toml",
    "apps/sgenaxis-desktop/package-lock.json",
    "apps/sgenaxis-desktop/package.json",
    "apps/sgenaxis-desktop/ui/a.test.cjs",
    "apps/sgenaxis-desktop/src-tauri/Cargo.toml",
    "scripts/check.py",
    "scripts/folder.py/__main__.py",
    "scripts/run.ps1",
    "scripts/run.sh",
    "scripts/twice.py",
    "scripts/Twice.py",
    "tests/test_a.py",
    "tests/test_b.py",
    "tests/more/test_c.py",
    "tools/board/more.py",
    "docs/board.json",
    "docs/pip.py",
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
    script_in("", system, line)
}

fn script_in(folder: &str, system: &str, line: &str) -> Direct {
    let folder = match folder {
        "" => String::new(),
        folder => format!("working-directory: {folder}\n"),
    };
    let line = line.replace('\n', "\n  ");
    step(system, &format!("{folder}run: |\n  {line}"))
}

fn assert_refers(found: &Direct, to: &[&str], case: &str) {
    assert!(found.unclear.is_empty(), "{case}: {found:?}");
    assert_eq!(paths(found), to, "{case}");
}

/// With a good value for each part that may differ.
fn filled(line: &str) -> String {
    line.replace("<script>", "scripts/check.py")
        .replace("<tests>", "tests/test_a.py")
        .replace("<test>", "test_a.py")
        .replace("<name>", "eluslot-exec")
        .replace("<version>", "5.0.2")
}

fn system_of(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => "ubuntu",
        Shell::PowerShell => "windows",
    }
}

#[test]
fn s_p3_01_31_what_the_lines_start_or_name() {
    for (folder, system, line, to) in [
        (
            "",
            "ubuntu",
            "python -I scripts/check.py",
            &["scripts/check.py"][..],
        ),
        ("", "ubuntu", "python -I setup.py", &["setup.py"]),
        ("", "ubuntu", "pip install \"pytest==9.1.1\"", &[]),
        (
            "",
            "windows",
            "./.github/ai-dev-guard/guard.ps1",
            &[".github/ai-dev-guard/guard.ps1"],
        ),
        (
            "",
            "windows",
            "python -I -m unittest discover -s tests -p test_a.py -v",
            &["tests", "tests/test_a.py"],
        ),
        (
            "",
            "windows",
            "python -I -m pytest -o pythonpath=. tests/test_a.py tests/test_b.py -q",
            &["tests", "tests/test_a.py", "tests/test_b.py"],
        ),
        (
            "",
            "windows",
            "python -I scripts/check.py --output $fixture",
            &["scripts/check.py"],
        ),
        (
            "",
            "windows",
            "cargo --version\nif ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }\n",
            &[],
        ),
        (
            APP,
            "ubuntu",
            "npm test --if-present\n\nnode --test ui/*test.cjs",
            &[
                APP,
                "apps/sgenaxis-desktop/package.json",
                "apps/sgenaxis-desktop/ui",
            ],
        ),
        (
            APP,
            "windows",
            "cargo test --workspace --locked",
            &[APP, "apps/sgenaxis-desktop/Cargo.toml"],
        ),
        (
            HOST,
            "windows",
            "cargo test --lib --locked",
            &[HOST, "apps/sgenaxis-desktop/src-tauri/Cargo.toml"],
        ),
    ] {
        assert_refers(&script_in(folder, system, line), to, line);
    }
    // What is named or looked for has to be there.
    let text = |line: &str| {
        format!("jobs:\n  a:\n    runs-on: windows-latest\n    steps:\n      - run: |\n          {line}\n")
    };
    for shape in SHAPES.iter().filter(|shape| shape.folder == ROOT) {
        let found = direct(&text(&filled(shape.line)), &Paths::new(["x"].into_iter()));
        let is_plain = shape.loads.is_empty() && !shape.line.contains("<script>");
        let is_of_bash = shape.shell == Shell::Bash;
        assert_eq!(
            found.unclear.is_empty(),
            is_plain && !is_of_bash,
            "{shape:?}"
        );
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
        // Forms that the workflows do not need, harmless or not.
        "python scripts/check.py",
        "python3 -I scripts/check.py",
        "python -I SCRIPTS/check.py",
        "python -I scripts/twice.py",
        "python -I scripts/folder.py",
        "python -I scripts",
        "python .",
        "python -I .",
        "scripts",
        "./scripts",
        "python -I ./scripts/check.py",
        "python -I scripts//check.py",
        "python -I docs/../scripts/check.py",
        "python -I docs/board.json",
        "python -I -c.py",
        "python -I scripts/check.py x",
        "python -I scripts/check.py ",
        "python -I setup.py\n python -I scripts/check.py",
        "python  -I scripts/check.py",
        "python -I\tscripts/check.py",
        "python -I -B scripts/check.py",
        "python -I 'scripts/check.py'",
        "python -I 文件/x.py",
        "python -m pip install pytest==9.1.1",
        "pip install pytest==9.1.1",
        "pip install \"pytest==9.1.1;x\"",
        "pip install \"pytest==x\"",
        "pip install \"more==9.1.1\"",
        "python -I -m pip install more==9.1.1",
        "echo done",
        "true",
        "exit 0",
        "# python -I scripts/check.py",
        "powershell scripts/run.ps1",
        "powershell scripts/check.py ';make'",
        "pwsh -File scripts/run.ps1",
        "pwsh -More -File scripts/run.ps1",
        "bash scripts/run.sh",
        "bash --more scripts/run.sh",
        "./scripts/run.ps1",
        "./.github/ai-dev-guard/guard.ps1 x",
        "./.github/ai-dev-guard/../ai-dev-guard/guard.ps1",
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
        "FILE_COMMIT_PROBE_PATH=\"$HEAD_REF\"",
        "HEAD_REF=x python -I scripts/check.py",
    ] {
        for folder in ["", APP] {
            let found = script_in(folder, "ubuntu", line);
            assert!(!found.unclear.is_empty(), "{line}: {found:?}");
        }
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
        "python -I -m pytest -o pythonpath=. -q",
        "python -I -m pytest -o pythonpath=. tests -q",
        "python -I -m pytest -o pythonpath=. tests/more/test_c.py -q",
        "python -I -m pytest -o pythonpath=. setup.py -q",
        "python -I -m pytest -o pythonpath=. tests/test_a.py setup.py -q",
        "python -I -m pytest -o pythonpath=. tests/test_a.py tests/gone.py -q",
        "python -I -m pytest -o pythonpath=docs tests/test_a.py -q",
        "python -m pytest -o pythonpath=. tests/test_a.py -q",
        "python -I -m unittest discover -s tests -p test_*.py -v",
        "python -I -m unittest discover -s tests -p gone.py -v",
        "python -I -m unittest discover -s tests -p more/test_c.py -v",
        "python -I -m unittest discover -s docs -p pip.py -v",
        "dotnet tool install --global more --version 5.0.2",
        "dotnet tool install --global wix --version $normal",
        "$fixture = 'x'",
        "$env:FILE_COMMIT_PROBE_PATH = 'x'",
        "\"FILE_COMMIT_PROBE_PATH=x\" >> $env:GITHUB_ENV",
    ] {
        for folder in ["", APP, HOST] {
            let found = script_in(folder, "windows", line);
            assert!(!found.unclear.is_empty(), "{line}: {found:?}");
        }
    }
    // A system or a shell that the workflows do not have.
    let line = "python -I scripts/check.py";
    for system in ["${{ matrix.os }}", "macos", "self-hosted", "ubuntu-22.04"] {
        assert!(!script(system, line).unclear.is_empty(), "{system}");
    }
    for shell in ["cmd", "python", "bash {0}", "sh", "powershell", "Bash"] {
        for system in ["ubuntu", "windows"] {
            let found = step(system, &format!("run: {line}\nshell: {shell}"));
            assert!(!found.unclear.is_empty(), "{shell}");
        }
    }
}

#[test]
fn s_p3_01_31_the_folder_of_a_step_counts() {
    // Each line only in the folder and the shell in which it is needed.
    for shape in SHAPES {
        for folder in [ROOT, APP, HOST] {
            for shell in [Shell::Bash, Shell::PowerShell] {
                let found = script_in(folder, system_of(shell), &filled(shape.line));
                let is_needed = SHAPES.iter().any(|other| {
                    (other.line, other.folder, other.shell) == (shape.line, folder, shell)
                });
                let case = format!("{shape:?} {folder} {shell:?}: {found:?}");
                assert_eq!(found.unclear.is_empty(), is_needed, "{case}");
                // The folder itself is looked at as well.
                assert!(folder == ROOT || paths(&found).contains(&folder), "{case}");
            }
        }
    }
    for folder in [
        "docs",
        "apps",
        "tests",
        "scripts",
        ".",
        "./",
        "./apps/sgenaxis-desktop",
        "apps/sgenaxis-desktop/",
        "Apps/sgenaxis-desktop",
        "apps/sgenaxis-desktop/ui",
        "${{ github.workspace }}",
        "..",
        "/x",
    ] {
        for shape in SHAPES {
            let found = script_in(folder, system_of(shape.shell), &filled(shape.line));
            assert!(!found.unclear.is_empty(), "{folder}: {shape:?}");
        }
    }
    let all = "defaults:\n  run:\n    working-directory: docs\njobs:
  a:
    runs-on: ubuntu-latest
    steps:
      - run: python -I setup.py
";
    assert!(of(all).unclear.contains(&1));
}

#[test]
fn s_p3_01_31_variables_settings_and_actions() {
    let env = |name: &str, value: &str| {
        step(
            "ubuntu",
            &format!("run: python -I setup.py\nenv:\n  {name}: {value}"),
        )
    };
    for (name, value, file) in VARIABLES {
        let mut to = vec!["setup.py"];
        to.splice(0..0, file);
        assert_refers(&env(name, value), &to, name);
        for other in [
            "scripts/check.py",
            "x",
            "${{ github.event.x }}",
            "${{ secrets.ONE }}",
            "[x]",
        ] {
            assert!(!env(name, other).unclear.is_empty(), "{name}: {other}");
        }
    }
    assert!(!env(
        "FILE_COMMIT_PROBE_PATH",
        "${{ github.event.pull_request.head.ref }}"
    )
    .unclear
    .is_empty());
    for name in [
        "PYTHONPATH",
        "PATH",
        "NODE_OPTIONS",
        "BASH_ENV",
        "RUSTC_WRAPPER",
        "board_path",
    ] {
        assert!(!env(name, "docs/board.json").unclear.is_empty(), "{name}");
        let text = "jobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: python -I setup.py\n";
        assert!(!of(&format!("env:\n  {name}: x\n{text}")).unclear.is_empty());
        assert!(!of(&text.replace(
            "    steps",
            &format!("    env:\n      {name}: x\n    steps")
        ))
        .unclear
        .is_empty());
    }
    let found = step("ubuntu", "run: python -I setup.py\nenv: x");
    assert!(!found.unclear.is_empty());
    for (action, setting) in ACTIONS {
        let plain = format!("uses: {action}");
        assert_refers(&step("ubuntu", &plain), &[], action);
        let Some(setting) = setting else { continue };
        for (with, is_known) in [
            (format!("{setting}: 20"), true),
            (format!("{setting}: '3.12'"), true),
            (format!("{setting}: x"), false),
            (format!("{setting}: [1]"), false),
            (format!("{setting}: 1\n  more: 1"), false),
            ("ref: 1".to_owned(), false),
        ] {
            let found = step("ubuntu", &format!("{plain}\nwith:\n  {with}"));
            assert_eq!(found.unclear.is_empty(), is_known, "{action} {with}");
        }
    }
    for action in [
        "someone/else@v1",
        "actions/checkout",
        "actions/checkout@",
        "actions/checkout@v3",
        "actions/checkout@v4x",
        "actions/checkout@${{ github.ref }}",
        "actions/checkout/more@v4",
        "docker://x",
        "./.github/actions/own",
        "./.github/actions/gone",
        "dtolnay/rust-toolchain@stable\nwith:\n  toolchain: 1",
        "actions/checkout@v4\nenv:\n  BOARD_PATH: docs/board.json",
        "actions/checkout@v4\nrun: python -I setup.py",
        "actions/checkout@v4\nwith: x",
    ] {
        let found = step("ubuntu", &format!("uses: {action}"));
        assert!(!found.unclear.is_empty(), "{action}");
    }
    for (condition, is_known) in [
        (CONDITION, true),
        ("always()", false),
        ("", false),
        ("[x]", false),
    ] {
        for what in ["uses: actions/checkout@v4", "run: python -I setup.py"] {
            let found = step("ubuntu", &format!("{what}\nif: {condition}"));
            assert_eq!(found.unclear.is_empty(), is_known, "{what} {condition}");
        }
    }
    // Another workflow cannot be followed, so nothing is said about it.
    for other in [
        "./.github/workflows/called.yml",
        "a/b/.github/workflows/called.yml@v1",
    ] {
        let found = of(&format!("jobs:\n  a:\n    uses: {other}\n"));
        assert!(!found.unclear.is_empty(), "{other}");
    }
}

/// A line is taken as a whole: one sign or one word more or less, and it is not known.
#[test]
fn s_p3_01_31_lines_are_read_as_the_shells_do() {
    let more = [
        "x",
        "-c",
        "--",
        ";",
        "&",
        "|",
        "#",
        "$x",
        "'",
        "\"",
        "`",
        "\\",
        ">x",
        "2>&1",
        "",
        "docs/pip.py",
    ];
    for shape in SHAPES {
        let line = filled(shape.line);
        let assert_unclear = |line: &str| {
            let found = script_in(shape.folder, system_of(shape.shell), line);
            assert!(!found.unclear.is_empty(), "{line:?}: {found:?}");
        };
        let words: Vec<&str> = line.split(' ').collect();
        for at in 0..words.len() {
            let mut fewer = words.clone();
            fewer.remove(at);
            let rest = fewer.join(" ");
            // Nothing at all is a known line, and so is the script without what follows it.
            let is_known = rest.is_empty() || SHAPES.iter().any(|s| filled(s.line) == rest);
            assert!(!is_known || words.len() == 1, "{rest}");
            if !rest.is_empty() {
                assert_unclear(&rest);
            }
        }
        for at in 0..=words.len() {
            // How far in the first line is says nothing.
            for word in more.iter().filter(|word| at > 0 || !word.is_empty()) {
                let mut others = words.clone();
                others.insert(at, word);
                assert_unclear(&others.join(" "));
            }
        }
        // Behind, in front of and within every word.
        for (at, _) in line.char_indices() {
            for sign in [
                ";", "&", "|", "'", "\"", "`", "\\", "$", "#", ">", "(", "\t", "\u{a0}",
            ] {
                let mut other = line.clone();
                other.insert_str(at, sign);
                assert_unclear(&other);
            }
        }
        // Programs and files are written just like this.
        for changed in [line.to_uppercase(), line.to_lowercase()] {
            if changed != line {
                assert_unclear(&changed);
            }
        }
        for behind in [" ", ";", " \\", " `", "\\", " #x", " && make"] {
            assert_unclear(&format!("{line}{behind}"));
        }
        // And each other line next to it is looked at for itself.
        let found = script_in(
            shape.folder,
            system_of(shape.shell),
            &format!("{line}\nmake\n{line}"),
        );
        assert_eq!(found.unclear.len(), 1, "{line}: {found:?}");
    }
    // The end of the file or of the line is no difference.
    let found = script("ubuntu", "python -I setup.py\r\npython -I scripts/check.py");
    assert_refers(&found, &["scripts/check.py", "setup.py"], "CRLF");
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn workflow(name: &str) -> String {
    let path = root().join(".github/workflows").join(name);
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

/// Nothing is accepted that none of the three has. Whoever takes a form out of a workflow
/// takes it out of the tool as well.
#[test]
fn s_p3_01_31_every_shape_is_needed() {
    let all = ["ai-dev-guard.yml", "pr-gate.yml", "rust-gate.yml"].map(workflow);
    let all = all.join("\n");
    let lines: Vec<&str> = all
        .lines()
        .map(|line| line.trim_start().trim_start_matches("- "))
        .collect();
    let has = |line: &str| lines.contains(&line);
    for shape in SHAPES {
        let (file, step) = shape.needed_by;
        let text = workflow(file);
        let (_, step) = text
            .split_once(&format!("- name: {step}\n"))
            .unwrap_or_else(|| panic!("{shape:?}"));
        let step = step.split("\n      - ").next().unwrap();
        let mut of_step = step.lines().map(|line| line.trim_start());
        let is_there = of_step.any(|line| {
            shape
                .files_of(line.strip_prefix("run: ").unwrap_or(line))
                .is_some()
        });
        assert!(is_there, "{shape:?}");
        let folder = step
            .lines()
            .find_map(|line| line.trim_start().strip_prefix("working-directory: "));
        assert_eq!(folder.unwrap_or_default(), shape.folder, "{shape:?}");
    }
    for (i, shape) in SHAPES.iter().enumerate() {
        let is_twice = SHAPES[..i]
            .iter()
            .any(|s| (s.line, s.folder, s.shell) == (shape.line, shape.folder, shape.shell));
        assert!(!is_twice, "{shape:?}");
    }
    for (system, shell, _) in SYSTEMS {
        // The steps of a job that runs on it.
        let is_there = all.split("\n    runs-on: ").skip(1).any(|job| {
            job.starts_with(&format!("{system}\n"))
                && job.split("\n      - ").any(|step| {
                    let of_step = step
                        .lines()
                        .find_map(|line| line.trim_start().strip_prefix("shell: "));
                    step.contains("run: ") && of_step == shell
                })
        });
        assert!(is_there, "{system} {shell:?}");
    }
    let keys = [
        (0, &OF_WORKFLOW[..]),
        (4, &OF_JOB),
        (8, &OF_RUN),
        (8, &OF_USES),
    ];
    for (indent, keys) in keys {
        for key in keys {
            let is_there = all.lines().any(|line| {
                let line = line.replacen("      - ", "        ", 1);
                let rest = line.strip_prefix(&" ".repeat(indent));
                rest.is_some_and(|rest| rest.starts_with(&format!("{key}:")))
            });
            assert!(is_there, "{key}");
        }
    }
    assert!(has(&format!("if: {CONDITION}")));
    for (action, setting) in ACTIONS {
        assert!(has(&format!("uses: {action}")));
        assert!(setting.map_or(true, |s| lines
            .iter()
            .any(|line| line.starts_with(&format!("{s}: ")))));
    }
    for (name, value, _) in VARIABLES {
        assert!(
            has(&format!("{name}: {value}")) || has(&format!("{name}: '{value}'")),
            "{name}"
        );
    }
}

/// YAML has many ways to write the same; only the usual ones are taken.
#[test]
fn s_p3_01_31_other_forms_of_yaml_are_unclear() {
    let good =
        "jobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: python -I setup.py\n";
    assert_refers(&of(good), &["setup.py"], good);
    assert_refers(&of(&good.replace('\n', "\r\n")), &["setup.py"], "CRLF");
    for (from, to) in [
        (
            "- run: python -I setup.py",
            "- run: python -I setup.py\n        env:\n          A: &a x",
        ),
        (
            "- run: python -I setup.py",
            "- run: python -I setup.py\n        working-directory: \"a\\x2fb\"",
        ),
        (
            "- run: python -I setup.py",
            "- run: >\n          python -I setup.py",
        ),
        (
            "- run: python -I setup.py",
            "- run: |\n\n          python -I setup.py",
        ),
        ("- run: python -I setup.py", "- \"run\": python -I setup.py"),
        ("- run: python -I setup.py", "- run: &a python -I setup.py"),
        ("- run: python -I setup.py", "- run: *a"),
        (
            "- run: python -I setup.py",
            "- run: !!str python -I setup.py",
        ),
        ("- run: python -I setup.py", "- { run: python -I setup.py }"),
        ("- run: python -I setup.py", "- run: \"echo \\x41\""),
        (
            "- run: python -I setup.py",
            "- run: python -I setup.py\n          more",
        ),
        (
            "- run: python -I setup.py",
            "- run: python -I setup.py\n        run: echo y",
        ),
        (
            "- run: python -I setup.py",
            "- run: python -I setup.py\n        more: y",
        ),
        ("- run: python -I setup.py", "- <<: x"),
        ("- run: python -I setup.py", "- - run: python -I setup.py"),
        ("- run: python -I setup.py", "- x"),
        ("- run: python -I setup.py", "- run: python -I setup.py # x"),
        (
            "- run: python -I setup.py",
            "- run: |-\n          python -I setup.py",
        ),
        (
            "- run: python -I setup.py",
            "- run: | # x\n          python -I setup.py",
        ),
        ("- run: python -I setup.py", "- run: [python -I setup.py]"),
        ("- run: python -I setup.py", "- run: 'python' -I 'setup.py'"),
        (
            "- run: python -I setup.py",
            "- run: python -I setup.py\n      - x",
        ),
        ("    steps:", "    container: x\n    steps:"),
        ("    steps:", "    services: x\n    steps:"),
        ("jobs:", "more: x\njobs:"),
        ("jobs:", "---\njobs:"),
        ("jobs:", "%YAML 1.2\njobs:"),
        ("jobs:", "x:"),
        ("  a:", "\ta:"),
        ("python -I setup.py", "python -I setup.py\u{2028}y"),
    ] {
        let text = good.replace(from, to);
        assert!(!of(&text).unclear.is_empty(), "{text}");
    }
    for (name, is_known) in [
        ("x y", true),
        ("'x'", true),
        ("x # y", false),
        ("'x' # y", false),
        ("'x''y'", false),
        ("\"x\"y\"", false),
        ("\"x\\ty\"", false),
    ] {
        let found = step("ubuntu", &format!("run: python -I setup.py\nname: {name}"));
        assert_eq!(found.unclear.is_empty(), is_known, "{name}");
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
    let root = root();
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
        app.to_owned(),
        of_app("src-tauri"),
        "scripts/prepare_packaging_test_fixture.py".to_owned(),
        "tests".to_owned(),
        "tests/test_rust_baseline_gate.py".to_owned(),
    ];
    of_rust.extend(tests.map(|name| format!("tests/{name}.py")));
    for (name, expected) in [
        (
            "ai-dev-guard.yml",
            vec![
                ".github/ai-dev-guard/guard.ps1".to_owned(),
                app.to_owned(),
                of_app("package-lock.json"),
                of_app("package.json"),
                of_app("ui"),
                "docs/board.json".to_owned(),
            ],
        ),
        ("pr-gate.yml", vec!["scripts/pd_ci_pr_gate.py".to_owned()]),
        ("rust-gate.yml", of_rust),
    ] {
        let text = workflow(name);
        let found = direct(&text, &all);
        assert!(found.unclear.is_empty(), "{name}: {:?}", found.unclear);
        let mut expected = expected;
        expected.sort_unstable();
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
