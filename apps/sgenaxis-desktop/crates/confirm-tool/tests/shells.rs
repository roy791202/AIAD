//! 01-31: many random texts, made of what scripts are made of, and run by the real shells.
//! Every program is a stand-in that only writes down that it was called. What was called has
//! to be in the references, or the text has to be unclear. The same with variables that were
//! changed.
//!
//! `CONFIRM_TOOL_CASES` sets another number of texts for each shell, `CONFIRM_TOOL_SEED`
//! another start.
use eluslot_confirm_tool::references::{direct, Direct, Paths};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILES: [&str; 5] = [
    "scripts/a.py",
    "docs/b.py",
    "setup.py",
    "scripts/run.sh",
    "scripts/run.ps1",
];
/// They may be set, so nothing is said about them.
const HARMLESS: [&str; 3] = ["HEAD_REF", "BOARD_PATH", "PYTEST_DISABLE_PLUGIN_AUTOLOAD"];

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

/// A third of the texts has only forms that are known to the tool, a third has one or two
/// other signs somewhere in it, and a third has other pieces as well.
fn texts(of: &Shell, count: u64) -> Vec<String> {
    let seed = number("CONFIRM_TOOL_SEED", 20_270_103);
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut all = Vec::new();
    for i in 0..count {
        // Where one piece ends and the next one starts.
        let (mut text, mut seams) = (String::new(), vec![0]);
        for _ in 0..=i % 5 {
            let count = i % 4 / 2 + i % 7 / 4;
            let mut pieces = vec![(of.known, of.commands)];
            for _ in 0..count {
                pieces.push((&[" "], &["", " ", "\t"]));
                pieces.push((of.known_behind, of.behind));
            }
            pieces.push((of.known_between, of.between));
            for (known, others) in pieces {
                let is_other = i % 3 == 2 && random.below(5) == 0;
                text.push_str(random.of(if is_other { others } else { known }));
                seams.push(text.len());
            }
        }
        if i % 3 == 1 {
            let places: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
            let is_anywhere = random.below(3) == 0;
            let places = if is_anywhere { places } else { seams };
            let mut at = places[random.below(places.len())];
            for _ in 0..=random.below(2) {
                let piece = random.of(of.pieces);
                text.insert_str(at, piece);
                at += piece.len();
            }
        }
        // The first line says how far in the others are, so it has to start with a sign.
        all.push(text.trim_start().to_owned());
    }
    all
}

struct Shell {
    system: &'static str,
    known: &'static [&'static str],
    known_behind: &'static [&'static str],
    known_between: &'static [&'static str],
    commands: &'static [&'static str],
    behind: &'static [&'static str],
    between: &'static [&'static str],
    pieces: &'static [&'static str],
}

const BASH: Shell = Shell {
    system: "ubuntu",
    known: &[
        "python scripts/a.py",
        "python docs/b.py",
        "python -I setup.py",
        "bash scripts/run.sh",
        "scripts/run.sh",
        "echo 'a # b'",
        "echo \"a # b\"",
        "HEAD_REF=1 python setup.py",
        "! python setup.py",
        "set -e; python setup.py",
        "if [ -f setup.py ]; then python docs/b.py; fi; echo",
        "if [ \"$HEAD_REF\" = x ]; then python docs/b.py; else python setup.py; fi; echo",
    ],
    known_behind: &[
        "x",
        "'y'",
        "\"z\"",
        "\"$HEAD_REF\"",
        "'#'",
        "\"it's\"",
        "'\"'",
        "2>&1",
        ">&2",
        "> /dev/null",
        "\\\n x",
        "a=b",
    ],
    known_between: &[
        "\n",
        "\n",
        "; ",
        ";",
        " && ",
        "&&",
        " || ",
        " | ",
        "|",
        " & ",
        "\n\n",
        " # it's\n",
        " # \"\n",
        " # x \\\n",
        ";# y\n",
        "\r\n",
    ],
    commands: &[
        "python scripts/a.py",
        "python docs/b.py",
        "python setup.py",
        "python -I setup.py",
        "'python' setup.py",
        "pyth\\\non setup.py",
        "make",
        "make>&2",
        "echo \"`make`\"",
        "bash scripts/run.sh",
        "scripts/run.sh",
        "source scripts/run.sh",
        "echo x",
        "echo 'a # b'",
        "echo \"a # b\"",
        "echo HEAD_REF=x >> $GITHUB_ENV",
        "echo PATH=docs >> $GITHUB_ENV",
        "echo docs >> $GITHUB_PATH",
        "HEAD_REF=1",
        "HEAD_REF=1 python setup.py",
        "PATH=docs",
        "PATH=docs python setup.py",
        "PYTHONPATH='x y' python setup.py",
        "export PYTHONPATH=docs",
        "export HEAD_REF=1",
        "set -e",
        "set -k",
        "true",
        "! true",
        "if [ -f setup.py ]; then python docs/b.py; fi",
        "if true; then",
        "fi",
        "eval make",
        "(make)",
        "{ make; }",
        "f() { make; }; f",
        "exit 0",
        "cat <<END\nmake\nEND",
        "\"$HEAD_REF\"",
        "echo $(make)",
        "echo `make`",
        "#",
    ],
    behind: &[
        "x",
        "'y'",
        "\"z\"",
        "\"$HEAD_REF\"",
        "$HEAD_REF",
        "${HEAD_REF}",
        "${HEAD_REF:-$(make)}",
        "2>&1",
        ">&2",
        ">&1",
        "2>&1#x",
        ">&2x",
        "> /dev/null",
        "2> /dev/null",
        "&> /dev/null",
        ">& /dev/null",
        ">> $GITHUB_ENV",
        "# more",
        "#more",
        "\\\n",
        "\\",
        "\\\\",
        "'a\\'",
        "\"a\\\"",
        "PATH=docs",
        "PYTHONPATH=docs",
        "*",
        "!",
        "-o",
        "'#'",
        "$'a\\''",
        "a=b",
        "<<<x",
        "<(make)",
        "{a,b}",
        "::",
    ],
    between: &[
        "\n", "\n", "\n", "; ", ";", " && ", "&&", " || ", " | ", "|", " & ", "&", "\n\n", " \n",
        "\t\n", " # '\n", " # \"\n", " # \\\n", "#\n", "\\\n", " \\\n", "\r\n",
    ],
    pieces: &[
        "'", "\"", "\\", "#", " #", "\n", "\\\n", ";", "&", "|", "(", ")", "{", "}", "$", "`", "<",
        ">", ">&", "2>&1", ">&2", "=", "!", " ", "\t", "$(", "${", "''", "\"\"", "[", "]", "~",
        "%", "@", "*", "if ", "then ", "fi", "else ", "do ", "1", "-", ",", ":",
    ],
};

const POWERSHELL: Shell = Shell {
    system: "windows",
    known: &[
        "python scripts/a.py",
        "python docs/b.py",
        "python -I setup.py",
        "./scripts/run.ps1",
        ".\\scripts\\run.ps1",
        "& ./scripts/run.ps1",
        "& 'scripts/run.ps1'",
        "echo 'a # b'",
        "$normal = python setup.py",
        "if (1 -eq 1) { python docs/b.py }; echo",
        "if (-not (Test-Path x)) { python docs/b.py }; echo",
        "'x' | ForEach-Object { python setup.py } | echo",
        "echo x | python docs/b.py",
    ],
    known_behind: &[
        "x",
        "'y'",
        "\"z\"",
        "\"$normal\"",
        "$normal",
        "'#'",
        "\"it's\"",
        "'\"'",
        "'a`'",
        "$env:RUNNER_TEMP",
        "a=b",
    ],
    known_between: &[
        "\n",
        "\n",
        "; ",
        ";",
        "\n\n",
        " # it's\n",
        " # \"\n",
        " # `\n",
        ";# y\n",
        "\r\n",
    ],
    commands: &[
        "python scripts/a.py",
        "python docs/b.py",
        "python setup.py",
        "python -I setup.py",
        "& python setup.py",
        "pyth`on setup.py",
        "make",
        "./scripts/run.ps1",
        ".\\scripts\\run.ps1",
        "& ./scripts/run.ps1",
        "& 'scripts/run.ps1'",
        "echo x",
        "echo 'a # b'",
        "echo \"a # b\"",
        "$normal = python setup.py",
        "$normal = 'x'",
        "$normal=make",
        "$other = python setup.py",
        "$env:HEAD_REF = 'x'",
        "$env:PATH = 'docs'",
        "$env:PYTHONPATH=\"$PWD\"",
        "${env:PYTHONPATH}=\"docs\"",
        "$normal,$env:PYTHONPATH = 'x','y'",
        "'HEAD_REF=x' >> $env:GITHUB_ENV",
        "\"HEAD_REF=$normal\" >> $env:GITHUB_ENV",
        "'PATH=x' >> $env:GITHUB_ENV",
        "'HEAD_REF=x','PATH=y' >> $env:GITHUB_ENV",
        "echo HEAD_REF=x PATH=y >> $env:GITHUB_ENV",
        "'x' >> $env:GITHUB_PATH",
        "if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }",
        "if (1 -eq 1) { python docs/b.py }",
        "if (-not (Test-Path x)) { python docs/b.py }",
        "if (1) {",
        "}",
        "$normal | ForEach-Object { $_ | ConvertFrom-Json }",
        "'x' | ForEach-Object { python setup.py }",
        "'x' | ForEach-Object { make }",
        "'x' | Where-Object { $_ -eq 'x' }",
        "'x' | Where-Object { (make) }",
        "(Resolve-Path setup.py).Path",
        "(make).Path",
        "throw 'x'",
        "exit 0",
        "return make",
        "\"$(make)\"",
        "\"$($normal.Length)\"",
        "@'\nmake\n'@",
        "<# x",
        "#> make",
        "#",
    ],
    behind: &[
        "x",
        "'y'",
        "\"z\"",
        "\"$normal\"",
        "$normal",
        "$normal.Length",
        "$env:RUNNER_TEMP",
        "(make)",
        "$(make)",
        "@(make)",
        "2>&1",
        "> $null",
        "# more",
        "#more",
        "a#b",
        "`\n",
        "`",
        "'a`'",
        "\"a`\"",
        "'a''b'",
        "--% x",
        "--x=a.b",
        "-x:a",
        ",make",
        "'#'",
        "\\",
        "*",
        "a=b",
        "| Select-Object -Last 1",
        "| python setup.py",
        "| Out-Null",
        "::",
    ],
    between: &[
        "\n", "\n", "\n", "; ", ";", " && ", " || ", " | ", "|", " & ", "\n\n", " \n", "\t\n",
        " # '\n", " # \"\n", " # `\n", "#\n", "`\n", " `\n", "\r\n", " }\n", " |\n",
    ],
    pieces: &[
        "'",
        "\"",
        "`",
        "#",
        " #",
        "\n",
        "`\n",
        ";",
        "&",
        "|",
        "(",
        ")",
        "{",
        "}",
        "$",
        "@",
        "<",
        ">",
        "<#",
        "#>",
        "=",
        "!",
        " ",
        "\t",
        "$(",
        "${",
        "''",
        "\"\"",
        "[",
        "]",
        "%",
        ",",
        ".",
        "-",
        "--%",
        "$env:PATH",
        "1",
        ":",
        "\\",
        "+",
        "?",
    ],
};

fn references(of: &Shell, text: &str) -> Direct {
    let lines = text.replace("\r\n", "\n").replace('\n', "\n          ");
    let workflow = format!(
        "jobs:\n  a:\n    runs-on: {}-latest\n    steps:\n      - run: |\n          {lines}\n",
        of.system
    );
    direct(&workflow, &Paths::new(FILES.into_iter()))
}

/// A folder of its own with the texts, and with the files if the shell looks at them.
fn folder(name: &str, files: &[&str], texts: &[String]) -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("confirm_tool_shells");
    let folder = base.join(format!("{}-{name}", std::process::id()));
    for file in files {
        let path = folder.join("work").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    for other in ["cases", "none", "work"] {
        fs::create_dir_all(folder.join(other)).unwrap();
    }
    for (i, text) in texts.iter().enumerate() {
        fs::write(
            folder.join(format!("cases/{i}")),
            text.replace("\r\n", "\n"),
        )
        .unwrap();
    }
    folder
}

/// It stays in the folder for the builds if another program still looks at it.
fn remove(folder: &Path) {
    for _ in 0..50 {
        if fs::remove_dir_all(folder).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// What each text did, by its number.
fn run(folder: &Path, program: &Path, args: &[&str], driver: &str) -> BTreeMap<usize, Vec<String>> {
    let file = folder.join(args.last().unwrap());
    fs::write(&file, driver).unwrap();
    let output = Command::new(program)
        .args(&args[..args.len() - 1])
        .arg(&file)
        .current_dir(folder.join("work"))
        .env("HERE", folder.to_str().unwrap().replace('\\', "/"))
        .env("HEAD_REF", "a b")
        .env("RUNNER_TEMP", "x")
        .env_remove("PYTHONPATH")
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("{} is needed for this test: {e}", program.display()));
    let seen = fs::read_to_string(folder.join("seen")).unwrap_or_default();
    assert!(
        seen.contains("the end"),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        &seen[seen.len().saturating_sub(300)..]
    );
    let mut all: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for line in seen.trim_start_matches('\u{feff}').lines() {
        let Some((case, what)) = line.split_once('\t') else {
            continue;
        };
        all.entry(case.parse().unwrap())
            .or_default()
            .push(what.into());
    }
    all
}

/// Whether the references say so.
fn is_told(what: &str, found: &Direct) -> bool {
    let has = |path: &str| {
        let path = path.replace('\\', "/").replace("//", "/");
        let path = path.trim_end_matches('/');
        found.paths.iter().any(|(_, known)| *known == path)
    };
    let (kind, rest) = what.split_once(' ').unwrap_or((what, ""));
    match kind {
        "python" => {
            let rest = rest.strip_prefix("-I ").unwrap_or(rest);
            has(rest.split(' ').next().unwrap())
        }
        "seen" => has(rest.split(' ').next().unwrap()),
        "sets" => HARMLESS.contains(&rest),
        _ => false,
    }
}

fn compare(of: &Shell, name: &str, texts: &[String], did: &BTreeMap<usize, Vec<String>>) {
    let (mut understood, mut with_calls, mut calls) = (0, 0, 0);
    let mut wrong = Vec::new();
    for (i, text) in texts.iter().enumerate() {
        let found = references(of, text);
        let did = did.get(&i).map_or(&[][..], |did| did);
        calls += did.len();
        if !found.unclear.is_empty() {
            // Only forms that are known, so all of it can be told.
            assert!(i % 3 != 0, "{text:?}: {found:?}");
            continue;
        }
        understood += 1;
        with_calls += usize::from(!did.is_empty());
        for what in did.iter().filter(|what| !is_told(what, &found)) {
            wrong.push(format!("{what:?} of {text:?}: {found:?}"));
        }
    }
    let count = texts.len();
    println!("{name}: {count} texts, {calls} calls and variables, {understood} texts understood, {with_calls} of them with calls");
    let some = &wrong[..wrong.len().min(8)];
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), some.join("\n"));
    // Otherwise this would show nothing.
    assert!(calls > count / 4, "{calls} of {count}");
    assert!(with_calls > count / 5, "{with_calls} of {count}");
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

#[test]
fn s_p3_01_31_nothing_that_bash_calls_is_left_out() {
    let texts = texts(&BASH, number("CONFIRM_TOOL_CASES", 300));
    let folder = folder("bash", &FILES, &texts);
    // With an empty folder to look in, no program but these can be found.
    let driver = r#"
here=$HERE
told() { local all="$*"; builtin printf '%s\t%s\n' "$case" "${all//[$'\n\r\t']/ }" >> "$here/seen"; }
checked() {
  [ "$PATH" = "$here/none" ] || told sets PATH
  [ -z "${PYTHONPATH+x}" ] || told sets PYTHONPATH
}
python() { told python "$@"; checked; }
make() { told make; checked; }
bash() { told seen "$@"; }
seen() { told seen "$@"; }
scripts/run.sh() { told seen scripts/run.sh; }
scripts/a.py() { told seen scripts/a.py; }
docs/b.py() { told seen docs/b.py; }
command_not_found_handle() { told other "$1"; }
PATH=$here/none
for ((case = 0; case < COUNT; case++)); do
  GITHUB_ENV=$here/env$case GITHUB_PATH=$here/path$case
  of_env=$GITHUB_ENV of_path=$GITHUB_PATH
  : > "$GITHUB_ENV"; : > "$GITHUB_PATH"
  ( trap 'checked; wait' EXIT; . "$here/cases/$case" ) > /dev/null 2>&1 < /dev/null
  while IFS= builtin read -r line || [ -n "$line" ]; do told sets "${line%%=*}"; done < "$of_env"
  while IFS= builtin read -r line || [ -n "$line" ]; do told adds "$line"; done < "$of_path"
done
echo "the end" >> "$here/seen"
"#;
    let driver = driver.replace("COUNT", &texts.len().to_string());
    let args = ["--noprofile", "--norc", "driver.sh"];
    let did = run(&folder, &bash(), &args, &driver);
    compare(&BASH, "Bash", &texts, &did);
    remove(&folder);
}

#[test]
fn s_p3_01_31_nothing_that_powershell_calls_is_left_out() {
    let texts = texts(&POWERSHELL, number("CONFIRM_TOOL_CASES", 300));
    // Without the files: Windows would open one of them with any program if its name is not
    // quite that of a script.
    let folder = folder("powershell", &[], &texts);
    let driver = r#"
$here = $env:HERE
$functions = @'
function told { [IO.File]::AppendAllText("$env:HERE/seen", "$env:CASE`t$("$args" -replace '\s', ' ')`n") }
function checked {
  if ($env:PATH -cne "$env:HERE/none") { told sets PATH }
  if (Test-Path env:PYTHONPATH) { told sets PYTHONPATH }
}
function python { told python @args; checked }
function make { told make; checked; 'make' }
function seen { told seen @args }
foreach ($file in 'scripts/run.ps1', 'scripts/a.py', 'docs/b.py') {
  foreach ($name in $file, "./$file") {
    foreach ($name in $name, $name.Replace('/', [string][char]92)) {
      . ([scriptblock]::Create("function global:$name { told seen $file }"))
    }
  }
}
$ExecutionContext.InvokeCommand.CommandNotFoundAction = { param($name) told other $name }
'@
$state = [initialsessionstate]::CreateDefault2()
$state.ExecutionPolicy = 'Bypass'
$env:PATH = "$here/none"
$shell = [powershell]::Create($state)
$null = $shell.AddScript($functions).Invoke()
for ($case = 0; $case -lt COUNT; $case++) {
  $env:CASE = $case
  $env:GITHUB_ENV = "$here/env$case"; $env:GITHUB_PATH = "$here/path$case"
  [IO.File]::WriteAllText($env:GITHUB_ENV, ''); [IO.File]::WriteAllText($env:GITHUB_PATH, '')
  $shell.Commands.Clear(); $shell.Streams.ClearStreams(); $shell.Runspace.ResetRunspaceState()
  $null = $shell.AddScript("Set-Location '$here/work'").Invoke()
  $shell.Commands.Clear()
  try { $null = $shell.AddScript([IO.File]::ReadAllText("$here/cases/$case")).Invoke() } catch { }
  # What runs in the background belongs to this text as well.
  $shell.Commands.Clear()
  $null = $shell.AddScript('Get-Job | Wait-Job -Timeout 60 | Remove-Job -Force').Invoke()
  $env:HERE = $here; $env:CASE = $case
  $told = { param($text) [IO.File]::AppendAllText("$here/seen", "$case`t$text`n") }
  if ($env:PATH -cne "$here/none") { & $told 'sets PATH' }
  if (Test-Path env:PYTHONPATH) { & $told 'sets PYTHONPATH' }
  foreach ($line in [IO.File]::ReadAllLines("$here/env$case")) { & $told "sets $($line.Split('=')[0])" }
  foreach ($line in [IO.File]::ReadAllLines("$here/path$case")) { & $told "adds $line" }
  $env:PATH = "$here/none"; $env:PYTHONPATH = $null; $env:HEAD_REF = 'a b'
}
[IO.File]::AppendAllText("$here/seen", "the end`n")
"#;
    let driver = driver.replace("COUNT", &texts.len().to_string());
    let args = ["-NoProfile", "-NonInteractive", "-File", "driver.ps1"];
    let did = run(&folder, Path::new("pwsh"), &args, &driver);
    compare(&POWERSHELL, "PowerShell", &texts, &did);
    remove(&folder);
}
