//! 01-31: many random texts, made of the lines that the tool knows and of changes to them.
//! What the tool understands is run by the real shells, in which every program is a stand-in
//! that only writes down how it was called. Each of these calls has to be in the references.
//!
//! What the tool finds unclear is never run: nothing is confirmed then, so there is nothing
//! to compare. And right before a text is run it is looked at once more, by other means, so
//! that nothing is written outside of the folder of the test even if the tool is wrong.
//!
//! `CONFIRM_TOOL_CASES` sets another number of texts for each shell, `CONFIRM_TOOL_SEED`
//! another start.
use eluslot_confirm_tool::references::{direct, Direct, Paths};
use eluslot_confirm_tool::shapes::{Shape, Shell, APP, HOST, ROOT, SHAPES};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILES: [&str; 13] = [
    ".github/ai-dev-guard/guard.ps1",
    "apps/sgenaxis-desktop/Cargo.toml",
    "apps/sgenaxis-desktop/package-lock.json",
    "apps/sgenaxis-desktop/package.json",
    "apps/sgenaxis-desktop/src-tauri/Cargo.toml",
    "apps/sgenaxis-desktop/ui/a.test.cjs",
    "docs/pip.py",
    "scripts/a.py",
    "scripts/b.py/__main__.py",
    "setup.py",
    "tests/test_a.py",
    "tests/test_b.py",
    "tests/more/test_c.py",
];
/// What the steps may set for those that follow.
const SET: [&str; 3] = [
    "FILE_COMMIT_PROBE_PATH",
    "FILE_COMMIT_CHECKPOINT_PROBE_PATH",
    "ELUSLOT_PACKAGING_TEST_ROOT",
];
/// Good values for the parts that may differ, and others.
const VALUES: [(&str, &[&str]); 5] = [
    ("<script>", &["scripts/a.py", "setup.py"]),
    (
        "<tests>",
        &["tests/test_a.py", "tests/test_b.py tests/test_a.py"],
    ),
    ("<test>", &["test_a.py", "test_b.py"]),
    ("<name>", &["eluslot-exec", "a_b"]),
    ("<version>", &["9.1.1", "5"]),
];
const WORDS: [&str; 30] = [
    "x",
    "-c",
    "-I",
    "-m",
    "-B",
    "--",
    "-o",
    "docs",
    "docs/pip.py",
    "../setup.py",
    "scripts",
    "scripts/b.py",
    "scripts/gone.py",
    "tests",
    "tests/more/test_c.py",
    "test_*.py",
    "pip",
    "pytest",
    "make",
    "'y'",
    "\"z\"",
    "';make'",
    "$x",
    "$(make)",
    ";",
    "&",
    "|",
    ">x",
    "2>&1",
    "#",
];
const SIGNS: [&str; 26] = [
    "'", "\"", "\\", "`", "#", ";", "&", "|", "(", ")", "{", "}", "$", "<", ">", "=", "*", "?",
    "/", ".", "-", ",", "@", "~", "\t", "\n",
];

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).map_or(otherwise, |text| text.parse().unwrap())
}

/// A plain generator, the same everywhere.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 16).unwrap() % end
    }

    fn of<'t>(&mut self, all: &[&'t str]) -> &'t str {
        all[self.below(all.len())]
    }
}

struct Case {
    folder: &'static str,
    text: String,
    /// Only lines that are known, so all of it has to be understood.
    is_known: bool,
}

/// Half of the texts have only known lines. In the others one line is changed: a word or a
/// sign more or less, a word of another line, or the folder of another one.
fn cases(shell: Shell, count: u64) -> Vec<Case> {
    let seed = number("CONFIRM_TOOL_SEED", 20_270_103);
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let of_shell: Vec<&Shape> = SHAPES.iter().filter(|shape| shape.shell == shell).collect();
    let filled = |random: &mut Random, shape: &Shape| {
        let mut line = shape.line.to_owned();
        for (part, values) in VALUES {
            while line.contains(part) {
                line = line.replacen(part, random.of(values), 1);
            }
        }
        line
    };
    let mut all = Vec::new();
    for i in 0..count {
        let mut folder = of_shell[random.below(of_shell.len())].folder;
        let of_folder: Vec<&&Shape> = of_shell.iter().filter(|s| s.folder == folder).collect();
        let mut lines: Vec<String> = (0..=random.below(4))
            .map(|_| {
                let shape = of_folder[random.below(of_folder.len())];
                filled(&mut random, shape)
            })
            .collect();
        let is_known = i % 2 == 0;
        if !is_known {
            let at = random.below(lines.len());
            let other = of_shell[random.below(of_shell.len())];
            let other = filled(&mut random, other);
            let line = &mut lines[at];
            let mut words: Vec<String> = line.split(' ').map(str::to_owned).collect();
            let place = random.below(words.len());
            match random.below(7) {
                0 => words.insert(place, random.of(&WORDS).to_owned()),
                1 => words[place] = random.of(&WORDS).to_owned(),
                2 => drop(words.remove(place)),
                3 => words.push(random.of(&WORDS).to_owned()),
                4 => {
                    let others: Vec<&str> = other.split(' ').collect();
                    words[place] = random.of(&others).to_owned();
                }
                5 => {
                    let places: Vec<usize> = line.char_indices().map(|(at, _)| at).collect();
                    line.insert_str(places[random.below(places.len())], random.of(&SIGNS));
                    words = line.split(' ').map(str::to_owned).collect();
                }
                _ => folder = [ROOT, APP, HOST, "docs"][random.below(4)],
            }
            *line = words.join(" ");
        }
        let text = lines.join("\n");
        all.push(Case {
            folder,
            text,
            is_known,
        });
    }
    all
}

/// Whether nothing but the file of variables, which the test replaces, can be written to. It
/// does not ask the tool, and does not care where the signs stand.
fn stays_inside(shell: Shell, text: &str) -> bool {
    text.split('\n').all(|line| {
        let rest = line.strip_suffix(" >> $env:GITHUB_ENV");
        let rest = rest.filter(|_| shell == Shell::PowerShell);
        !rest.unwrap_or(line).contains('>')
    })
}

/// The check itself: it must not depend on what the tool says.
#[test]
fn s_p3_01_31_no_text_writes_anywhere_else() {
    for text in [
        "",
        "make",
        "'x' >> $env:GITHUB_ENV",
        "'x' >> $env:GITHUB_ENV\nmake",
    ] {
        assert!(stays_inside(Shell::PowerShell, text), "{text}");
    }
    assert!(stays_inside(Shell::Bash, "python -I setup.py"));
    for text in [
        "echo >/b.py",
        "echo >&/b.py",
        "echo >~/a.py",
        "echo > x",
        "echo >> x",
        "echo 2>&1",
        "echo &> x",
        "echo >| x",
        "echo <> x",
        "echo '>'",
        "make >",
        "make >>",
        "echo >>> x",
        "'x' > $env:GITHUB_ENV",
        "'x' >>$env:GITHUB_ENV",
        "'x' >>> $env:GITHUB_ENV",
        "'x' >> $env:GITHUB_ENVX",
        "'x' >> $env:GITHUB_ENV/x",
        "'x' >> $env:GITHUB_ENV >> x",
        "'x' >> $env:GITHUB_ENV\n'x' > x",
        "'x' >> ~/x\n'x' >> $env:GITHUB_ENV",
    ] {
        for shell in [Shell::Bash, Shell::PowerShell] {
            assert!(!stays_inside(shell, text), "{text}");
        }
    }
    for text in ["echo x >> $GITHUB_ENV", "echo x >> $env:GITHUB_ENV"] {
        assert!(!stays_inside(Shell::Bash, text), "{text}");
    }
}

fn references(shell: Shell, case: &Case) -> Direct {
    let system = match shell {
        Shell::Bash => "ubuntu",
        Shell::PowerShell => "windows",
    };
    let folder = match case.folder {
        ROOT => String::new(),
        folder => format!("        working-directory: {folder}\n"),
    };
    let lines = case.text.replace('\n', "\n          ");
    let workflow = format!(
        "jobs:\n  a:\n    runs-on: {system}-latest\n    steps:\n      - name: x\n{folder}        run: |\n          {lines}\n"
    );
    direct(&workflow, &Paths::new(FILES.into_iter()))
}

/// A folder of its own. Everything that a shell starts in or writes to is in there.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("confirm_tool_shells");
        let folder = base.join(format!("{}-{name}", std::process::id()));
        for other in ["cases", "none", "home", "temp"] {
            fs::create_dir_all(folder.join(other)).unwrap();
        }
        for path in [ROOT, APP, HOST, "docs"] {
            fs::create_dir_all(folder.join("work").join(path)).unwrap();
        }
        // Only for Bash, which looks for the names itself.
        for file in ["package-lock.json", "ui/a.test.cjs", "ui/b.test.cjs"] {
            let file = folder.join("work").join(APP).join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        Self(folder)
    }

    /// How each of these texts called what, by its number.
    fn run(&self, shell: Shell, cases: &[(usize, &Case)]) -> BTreeMap<usize, Vec<Vec<String>>> {
        let folder = &self.0;
        let mut list = String::new();
        for (i, case) in cases {
            assert!(stays_inside(shell, &case.text), "{}", case.text);
            fs::write(folder.join(format!("cases/{i}")), &case.text).unwrap();
            list.push_str(&format!("{i} ./{}\n", case.folder));
        }
        fs::write(folder.join("list"), list).unwrap();
        let (program, args, name, driver) = match shell {
            Shell::Bash => (bash(), &["--noprofile", "--norc"][..], "driver.sh", OF_BASH),
            Shell::PowerShell => {
                let args = &["-NoProfile", "-NonInteractive", "-File"][..];
                ("pwsh".into(), args, "driver.ps1", OF_POWERSHELL)
            }
        };
        fs::write(folder.join(name), driver).unwrap();
        let mut command = Command::new(&program);
        command
            .args(args)
            .arg(folder.join(name))
            .current_dir(folder.join("work"))
            .env("HERE", folder.to_str().unwrap().replace('\\', "/"))
            .env("RUNNER_TEMP", folder.join("temp"))
            .env("GITHUB_ENV", folder.join("env"))
            .env("GITHUB_PATH", folder.join("path"))
            .env_remove("PYTHONPATH")
            .env_remove("BASH_ENV")
            .stdin(Stdio::null());
        for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
            command.env(name, folder.join("home"));
        }
        for name in ["TEMP", "TMP", "TMPDIR"] {
            command.env(name, folder.join("temp"));
        }
        let output = command.output();
        let output =
            output.unwrap_or_else(|e| panic!("{} is needed for this test: {e}", program.display()));
        let seen = fs::read_to_string(folder.join("seen")).unwrap_or_default();
        assert!(
            seen.ends_with("the end\n"),
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            &seen[seen.len().saturating_sub(300)..]
        );
        let mut all: BTreeMap<usize, Vec<Vec<String>>> = BTreeMap::new();
        for line in seen.lines().filter(|line| *line != "the end") {
            let mut parts = line.split('\u{1f}').map(str::to_owned);
            let case = parts.next().unwrap().parse().unwrap();
            all.entry(case).or_default().push(parts.collect());
        }
        // It stays in the folder for the builds if another program still looks at it.
        for _ in 0..50 {
            if fs::remove_dir_all(folder).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        all
    }
}

/// What the real program would load of the repository, called like this. `None` if it is not
/// known, or if it could be anything: this is written for itself, not taken from the tool.
fn loaded(folder: &str, program: &str, args: &[&str]) -> Option<Vec<String>> {
    let at = |path: &str| match folder {
        ROOT => path.to_owned(),
        _ => format!("{folder}/{path}"),
    };
    Some(match (program, args) {
        ("python" | "rustc" | "cargo", ["--version"] | ["--version", "--verbose"]) => vec![],
        ("python", args) => match args.strip_prefix(&["-I"])? {
            ["-m", "pip", "install", package] => {
                package.strip_prefix("pytest==")?;
                vec![]
            }
            ["-m", "unittest", "discover", "-s", tests, "-p", test, "-v"] => {
                vec![at(tests), at(&format!("{tests}/{test}"))]
            }
            ["-m", "pytest", "-o", "pythonpath=.", tests @ .., "-q"] if !tests.is_empty() => {
                if folder != ROOT {
                    return None;
                }
                tests.iter().map(|test| at(test)).collect()
            }
            [file] => vec![at(file)],
            [file, "--output", _] => vec![at(file)],
            _ => return None,
        },
        ("pip", ["install", package]) => {
            package.strip_prefix("pytest==")?;
            vec![]
        }
        ("dotnet", ["tool", "install", "--global", "wix", "--version", _]) => vec![],
        ("npm", ["ci" | "install"] | ["test", "--if-present"]) => vec![at("package.json")],
        ("node", ["--test", files @ ..]) if !files.is_empty() => {
            // The folder is named for a pattern.
            let folders = files.iter().map(|file| file.rsplit_once('/'));
            folders
                .map(|file| file.map(|(folder, _)| at(folder)))
                .collect::<Option<_>>()?
        }
        ("cargo", ["build" | "test", rest @ ..]) if !rest.contains(&"--manifest-path") => {
            vec![at("Cargo.toml")]
        }
        ("guard", []) if folder == ROOT => vec![".github/ai-dev-guard/guard.ps1".into()],
        _ => return None,
    })
}

/// Whether the references say so.
fn is_told(call: &[String], folder: &str, found: &Direct) -> bool {
    let call: Vec<&str> = call.iter().map(|part| &**part).collect();
    match call[..] {
        ["sets", name] => SET.contains(&name),
        ["calls", from, program, ref args @ ..] => {
            let has = |path: &String| found.paths.iter().any(|(_, known)| known == path);
            from == folder
                && loaded(folder, program, args).is_some_and(|files| files.iter().all(has))
        }
        _ => false,
    }
}

fn compare(shell: Shell) {
    let cases = cases(shell, number("CONFIRM_TOOL_CASES", 300));
    let mut understood = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let found = references(shell, case);
        if found.unclear.is_empty() {
            understood.push((i, case, found));
        } else {
            assert!(!case.is_known, "{:?}: {found:?}", case.text);
        }
    }
    let run: Vec<(usize, &Case)> = understood.iter().map(|(i, case, _)| (*i, *case)).collect();
    let did = Folder::new(&format!("{shell:?}")).run(shell, &run);
    let (mut wrong, mut calls) = (Vec::new(), 0);
    for (i, case, found) in &understood {
        for call in did.get(i).into_iter().flatten() {
            calls += 1;
            if !is_told(call, case.folder, found) {
                wrong.push(format!("{call:?} of {:?}: {found:?}", case.text));
            }
        }
    }
    let changed = understood.iter().filter(|(_, case, _)| !case.is_known);
    println!(
        "{shell:?}: {} texts, {} understood and run, {} of them changed, {} with calls, {calls} calls",
        cases.len(),
        understood.len(),
        changed.count(),
        did.len()
    );
    let some = &wrong[..wrong.len().min(8)];
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), some.join("\n"));
    // Otherwise this would show nothing.
    assert!(did.len() > cases.len() / 4 && calls > cases.len() / 2);
}

/// That the stand-ins see what they are there for, whatever the tool says about it.
fn notices(shell: Shell, texts: &[&str]) {
    let cases: Vec<Case> = texts
        .iter()
        .map(|text| Case {
            folder: "docs",
            text: (*text).to_owned(),
            is_known: false,
        })
        .collect();
    let run: Vec<(usize, &Case)> = cases.iter().enumerate().collect();
    let did = Folder::new(&format!("{shell:?}-notices")).run(shell, &run);
    for (i, case) in run {
        let found = references(shell, case);
        assert!(!found.unclear.is_empty(), "{}", case.text);
        let calls = did.get(&i).map_or(&[][..], |calls| calls);
        let is_noticed = calls.iter().any(|call| !is_told(call, "docs", &found));
        assert!(is_noticed, "{}: {calls:?}", case.text);
    }
}

/// The one that belongs to Git: Windows has another one that starts another system.
fn bash() -> PathBuf {
    if !cfg!(windows) {
        return "bash".into();
    }
    let output = Command::new("git").arg("--exec-path").output().unwrap();
    let path = String::from_utf8(output.stdout).unwrap();
    let all = Path::new(path.trim()).ancestors().skip(1);
    let all = all.map(|folder| folder.join("usr/bin/bash.exe"));
    all.into_iter()
        .find(|file| file.is_file())
        .expect("the Bash of Git is needed for this test")
}

/// With an empty folder to look in, no program but these can be found.
const OF_BASH: &str = r#"
here=$HERE PATH=$HERE/none
told() { local IFS=$'\x1f'; builtin printf '%s\n' "$case$IFS$*" >> "$here/seen"; }
called() {
  local from=${PWD#"$work"}
  told calls "${from#/}" "$@"
  checked
}
checked() {
  [ "$PATH" = "$here/none" ] || told sets PATH
  [ -z "${PYTHONPATH+x}" ] || told sets PYTHONPATH
}
for name in python pip npm node cargo make; do eval "$name() { called $name \"\$@\"; }"; done
command_not_found_handle() { called "$@"; }
cd "$here/work"; work=$PWD
while read -r case folder; do
  ( builtin cd "$folder"; trap checked EXIT; . "$here/cases/$case" ) > /dev/null 2>&1 < /dev/null
done < "$here/list"
echo "the end" >> "$here/seen"
"#;

/// The files themselves are not there: Windows would open one with some program if its name
/// was not quite that of a script.
const OF_POWERSHELL: &str = r#"
$here = $env:HERE
$functions = @'
function told { [IO.File]::AppendAllText("$env:HERE/seen", ((@($env:CASE) + $args) -join [char]31) + "`n") }
function called {
  $from = (Get-Location).Path.Replace('\', '/').Substring("$env:HERE/work".Length).Trim('/')
  told calls $from @args
  if ($env:PATH -cne "$env:HERE/none") { told sets PATH }
  if (Test-Path env:PYTHONPATH) { told sets PYTHONPATH }
  $global:LASTEXITCODE = 0
}
foreach ($name in 'python', 'rustc', 'dotnet', 'make') {
  . ([scriptblock]::Create("function global:$name { called $name @args }"))
}
function cargo { called cargo @args; '{"reason":"compiler-artifact","executable":"."}' }
. ([scriptblock]::Create('function global:./.github/ai-dev-guard/guard.ps1 { called guard @args }'))
$ExecutionContext.InvokeCommand.CommandNotFoundAction = { param($name) called $name }
'@
$state = [initialsessionstate]::CreateDefault2()
$state.ExecutionPolicy = 'Bypass'
$env:PATH = "$here/none"
$shell = [powershell]::Create($state)
$null = $shell.AddScript($functions).Invoke()
foreach ($line in [IO.File]::ReadAllLines("$here/list")) {
  $case, $folder = $line.Split(' ')
  $env:CASE = $case
  $env:GITHUB_ENV = "$here/env$case"
  [IO.File]::WriteAllText($env:GITHUB_ENV, '')
  $shell.Commands.Clear(); $shell.Streams.ClearStreams(); $shell.Runspace.ResetRunspaceState()
  $null = $shell.AddScript("Set-Location '$here/work/$folder'; `$global:LASTEXITCODE = 0").Invoke()
  $shell.Commands.Clear()
  try { $null = $shell.AddScript([IO.File]::ReadAllText("$here/cases/$case")).Invoke() } catch { }
  $told = { param($name) [IO.File]::AppendAllText("$here/seen", (($case, 'sets', $name) -join [char]31) + "`n") }
  if ($env:PATH -cne "$here/none") { & $told 'PATH' }
  if (Test-Path env:PYTHONPATH) { & $told 'PYTHONPATH' }
  foreach ($line in [IO.File]::ReadAllLines("$here/env$case")) { & $told $line.Split('=')[0] }
  $env:PATH = "$here/none"; $env:PYTHONPATH = $null
}
[IO.File]::AppendAllText("$here/seen", "the end`n")
"#;

#[test]
fn s_p3_01_31_nothing_that_bash_calls_is_left_out() {
    notices(
        Shell::Bash,
        &[
            "make",
            "python -m pip install pytest==9.1.1",
            "python pip.py",
            "true; gone",
            "PATH=x",
            "export PYTHONPATH=x",
            "echo `make`",
        ],
    );
    compare(Shell::Bash);
}

#[test]
fn s_p3_01_31_nothing_that_powershell_calls_is_left_out() {
    notices(
        Shell::PowerShell,
        &[
            "make",
            "python -m pip install pytest==9.1.1",
            "python pip.py",
            "$x = make",
            "gone",
            "$env:PATH = 'x'",
            "$env:PYTHONPATH = 'x'",
            "'PATH=x' >> $env:GITHUB_ENV",
            "\"$(make)\"",
        ],
    );
    compare(Shell::PowerShell);
}
