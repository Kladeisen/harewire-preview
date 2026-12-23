//! Everyday tools in the fence, with no settings for it: Python, Node, Git, Rust with Visual Studio's linker, npm and pip.
//! The person here is made up, and has keys in the usual places.

mod common;
use common::*;
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Instant,
};

struct Pc {
    testbed: Testbed,
    user: PathBuf,
    path: String,
    /// More for the top of the config.
    head: String,
}

fn pc() -> Pc {
    let testbed = Testbed::apart("fence-tools");
    let user = testbed.dir.parent().unwrap().join("user");
    fs::create_dir(&user).unwrap();
    fs::write(
        user.join(".gitconfig"),
        "[user]\n\tname = A Person\n\temail = person@example.com\n[url \"https://SECRET-TOKEN@example.com/\"]\n\tinsteadOf = https://example.com/\n",
    )
    .unwrap();
    fs::write(user.join(".npmrc"), "//registry.example.com/:_authToken=SECRET-TOKEN\n").unwrap();
    Pc { testbed, user, path: std::env::var("PATH").unwrap(), head: String::new() }
}

impl Pc {
    /// One command in the fence, and what came out of it.
    fn run(&self, command: &str, needs: &str) -> String {
        let steps = json!([{"tool": "shell", "args": {"command": command, "needs": needs}}]).to_string();
        let config = json!({"steps": serde_json::from_str::<serde_json::Value>(&steps).unwrap()});
        let config: toml::Value = serde_json::from_value(config).unwrap();
        let head = format!("fence = true\nallow = [\"shell\", \"shell with this-pc\"]\n{}", self.head);
        let text = format!(
            "{head}[loop]\nuse = \"loop.scripted\"\nconfig = {}\n[policy]\nuse = \"policy.grants\"\n[store]\nuse = \"store.sqlite\"\n\
             config = {{ path = \".harewire/runs.db\" }}\n[[tool]]\nuse = \"shell\"\n",
            toml_edit_inline(&config)
        );
        fs::write(self.testbed.dir.join("harewire.toml"), text).unwrap();
        let mut c = self.testbed.command(&["do the job please", "--trust"]);
        c.env("USERPROFILE", &self.user).env("APPDATA", self.user.join("Roaming")).env("PATH", &self.path);
        c.env("HOMEDRIVE", "C:").env("HOMEPATH", &self.user.display().to_string()[2..]);
        let ran = finish(c);
        let project = harewire::project::Project::load(&self.testbed.dir.join("harewire.toml")).unwrap();
        let mut store = harewire::history::store(&project).unwrap();
        let run = harewire::history::find_run(&mut *store, "last").unwrap();
        let events = store.events(&run).unwrap();
        let end = events.iter().rfind(|e| e.kind == "tool.outcome");
        end.unwrap_or_else(|| panic!("{}{}", ran.out, ran.err)).data["output"].as_str().unwrap().into()
    }
}

/// A value as TOML on one line.
fn toml_edit_inline(value: &toml::Value) -> String {
    match value {
        toml::Value::Table(t) => {
            let fields: Vec<_> = t.iter().map(|(k, v)| format!("{k} = {}", toml_edit_inline(v))).collect();
            format!("{{ {} }}", fields.join(", "))
        }
        toml::Value::Array(a) => format!("[{}]", a.iter().map(toml_edit_inline).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

#[test]
fn python_and_node() {
    let pc = pc();
    fs::write(
        pc.testbed.dir.join("t.py"),
        "import subprocess, sys, tempfile, unittest, multiprocessing, sqlite3, ssl\nclass T(unittest.TestCase):\n    def test(self):\n        \
         with tempfile.TemporaryDirectory() as d: open(d + '/x', 'w').write('æøå')\n        \
         self.assertEqual(subprocess.run([sys.executable, '-c', 'print(1)'], capture_output=True).stdout.strip(), b'1')\n        \
         sqlite3.connect('t.db').execute('create table t (x)')\nunittest.main()\n",
    )
    .unwrap();
    fs::write(
        pc.testbed.dir.join("t.mjs"),
        "import { execSync } from 'node:child_process'; import test from 'node:test'; import fs from 'node:fs'; import os from 'node:os';\n\
         test('it', () => { fs.mkdtempSync(os.tmpdir() + '/x'); console.log('child says', execSync('echo hi').toString()); });\n",
    )
    .unwrap();
    let out = pc.run("python t.py & node --test t.mjs", "");
    assert!(
        out.contains("Ran 1 test") && out.contains("OK") && out.contains("pass 1") && !out.contains("[This looks"),
        "{out}"
    );
    // A venv in the project finds the Python that it came from.
    let out = pc.run(
        "python -m venv .venv & .venv\\Scripts\\python -c \"import sys; print(sys.prefix != sys.base_prefix)\"",
        "",
    );
    assert!(out.contains("True"), "{out}");
    let out = pc.run("powershell -NoProfile -Command \"(Get-ChildItem -Name) -join ','\"", "");
    assert!(out.contains("t.mjs"), "{out}");
}

#[test]
fn git_knows_who_the_person_is_and_not_their_keys() {
    let pc = pc();
    // Making a repository is a thing of its own: its hooks and settings run and count outside of the fence later.
    assert!(pc.run("git init", "").contains("refused by the fence"));
    let git = |args: &[&str]| {
        assert!(Command::new("git").args(args).current_dir(&pc.testbed.dir).status().unwrap().success())
    };
    git(&["init", "-q"]);
    fs::write(pc.testbed.dir.join("a.txt"), "one\n").unwrap();
    let out = pc.run("git add a.txt && git commit -m first && git status --short && git log --format=%an/%ae", "");
    assert!(out.contains("A Person/person@example.com") && !out.contains("[exit code"), "{out}");
    assert!(!out.contains("Permission denied") && !out.contains(".harewire"), "{out}");
    let out = pc.run("git switch -c other && echo two>> a.txt && git commit -am second && git switch - && git merge other && git diff HEAD~1 --stat", "");
    assert!(out.contains("a.txt | 1 +"), "{out}");
    // Neither in the settings that git goes by, nor in the file they came from.
    let out = pc.run("git config --list --show-origin & type %GIT_CONFIG_GLOBAL% & type \"%USERPROFILE%\\.gitconfig\" & type \"%USERPROFILE%\\.npmrc\"", "");
    assert!(out.contains("A Person") && !out.contains("SECRET-TOKEN"), "{out}");
    // The project's own name for a person goes before.
    git(&["config", "user.email", "work@example.com"]);
    let out = pc.run("git commit --allow-empty -m third && git log -1 --format=%ae", "");
    assert!(out.contains("work@example.com"), "{out}");
}

#[test]
fn rust_with_visual_studios_linker() {
    let mut pc = pc();
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.toolchain");
    let Ok(tools) = tools.canonicalize() else {
        eprintln!("not tried: there is no .toolchain here");
        return;
    };
    // As rustup sets it up in the user folder, with the key for publishing beside it.
    same_files(&tools.join("cargo"), &pc.user.join(".cargo"));
    same_files(&tools.join("rustup"), &pc.user.join(".rustup"));
    pc.path = format!("{};{}", pc.user.join(r".cargo\bin").display(), pc.path);
    fs::write(pc.user.join(".cargo/credentials.toml"), "SECRET-TOKEN").unwrap();
    fs::create_dir(pc.testbed.dir.join("src")).unwrap();
    let regex = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let regex = regex.lines().find(|l| l.starts_with("regex-lite")).unwrap();
    fs::write(
        pc.testbed.dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"b\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\n{regex}\n[workspace]\n"
        ),
    )
    .unwrap();
    let main = "fn main() { println!(\"{}\", regex_lite::Regex::new(\"b.*t\").unwrap().is_match(\"built\")); }\n#[test]\nfn it() {}\n";
    fs::write(pc.testbed.dir.join("src/main.rs"), main).unwrap();
    let out = pc.run("cargo test -j 4 2>&1 && cargo run -q 2>&1", "");
    assert!(out.contains("test it ... ok") && out.trim_end().ends_with("true"), "{out}");
    let out = pc.run("type \"%USERPROFILE%\\.cargo\\credentials.toml\"", "");
    assert!(!out.contains("SECRET-TOKEN"), "{out}");
}

/// The folder `from` again as `to`, without copying a byte.
fn same_files(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        match entry.path().is_dir() {
            true => same_files(&entry.path(), &to.join(entry.file_name())),
            false => fs::hard_link(entry.path(), to.join(entry.file_name())).unwrap(),
        }
    }
}

/// fnm and nvm put a link on PATH, and a project can be reached through one. pnpm has links between the parts of a project.
#[test]
fn links_that_tools_are_reached_through() {
    let mut pc = pc();
    let link = |from: &Path, to: &Path| {
        let plain = |p: &Path| p.display().to_string().replace('/', "\\");
        let made = Command::new("cmd").args(["/c", "mklink", "/J", &plain(from), &plain(to)]).output().unwrap();
        assert!(made.status.success(), "{}", from.display());
    };
    let node = std::env::split_paths(&pc.path).find(|f| f.join("node.exe").is_file()).unwrap();
    let shell = pc.user.join("multishell");
    link(&shell, &node);
    let system = std::env::var("SystemRoot").unwrap();
    pc.path = format!("{};{system}\\System32;{system}", shell.display());
    fs::create_dir_all(pc.testbed.dir.join("node_modules/.pnpm/dep")).unwrap();
    fs::write(pc.testbed.dir.join("node_modules/.pnpm/dep/index.js"), "module.exports = 'from dep'").unwrap();
    link(&pc.testbed.dir.join("node_modules/dep"), &pc.testbed.dir.join("node_modules/.pnpm/dep"));
    // The project by another name.
    let real = pc.testbed.dir.clone();
    pc.testbed.dir = real.parent().unwrap().join("by-link");
    link(&pc.testbed.dir, &real);
    let out = pc.run("node -p \"require('dep')\" & echo made> made.txt", "");
    assert!(out.contains("from dep") && real.join("made.txt").exists(), "{out}");
}

/// A registry for npm and one for pip, with one package each.
fn registry(dir: &Path) -> u16 {
    fs::create_dir_all(dir).unwrap();
    let make = "import tarfile, zipfile, io\n\
        def add(t, name, text):\n    i = tarfile.TarInfo(name); i.size = len(text); t.addfile(i, io.BytesIO(text.encode()))\n\
        with tarfile.open('tiny-one-1.0.0.tgz', 'w:gz') as t:\n    \
        add(t, 'package/package.json', '{\"name\":\"tiny-one\",\"version\":\"1.0.0\",\"main\":\"i.js\"}')\n    \
        add(t, 'package/i.js', 'module.exports = \"from tiny-one\"')\n\
        with zipfile.ZipFile('tinywheel-1.0-py3-none-any.whl', 'w') as z:\n    \
        z.writestr('tinywheel.py', 'x = \"from tinywheel\"')\n    d = 'tinywheel-1.0.dist-info/'\n    \
        z.writestr(d + 'METADATA', 'Metadata-Version: 2.1\\nName: tinywheel\\nVersion: 1.0\\n')\n    \
        z.writestr(d + 'WHEEL', 'Wheel-Version: 1.0\\nGenerator: x\\nRoot-Is-Purelib: true\\nTag: py3-none-any\\n')\n    \
        z.writestr(d + 'RECORD', 'tinywheel.py,,\\n')\n";
    fs::write(dir.join("make.py"), make).unwrap();
    assert!(Command::new("python").arg("make.py").current_dir(dir).status().unwrap().success());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let dir = dir.to_path_buf();
    thread::spawn(move || {
        for socket in server.incoming().flatten() {
            let dir = dir.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(socket);
                let (mut first, mut line) = (String::new(), String::new());
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    if first.is_empty() {
                        first.clone_from(&line);
                    }
                    line.clear();
                }
                let path = first.split(' ').nth(1).unwrap_or_default();
                let wheel = "tinywheel-1.0-py3-none-any.whl";
                let (kind, body) = match path {
                    "/tiny-one" => {
                        let tarball = format!("http://127.0.0.1:{port}/tiny-one-1.0.0.tgz");
                        let one = json!({"name": "tiny-one", "version": "1.0.0", "dist": {"tarball": tarball}});
                        let all =
                            json!({"name": "tiny-one", "dist-tags": {"latest": "1.0.0"}, "versions": {"1.0.0": one}});
                        ("application/json", all.to_string().into_bytes())
                    }
                    "/simple/tinywheel/" => ("text/html", format!("<a href=\"/{wheel}\">{wheel}</a>").into_bytes()),
                    file => (
                        "application/octet-stream",
                        fs::read(dir.join(file.trim_start_matches('/'))).unwrap_or_default(),
                    ),
                };
                let head = format!(
                    "HTTP/1.1 200 X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let mut socket = reader.into_inner();
                let _ = socket.write_all(head.as_bytes()).and_then(|()| socket.write_all(&body));
            });
        }
    });
    port
}

#[test]
fn npm_and_pip_with_a_server_that_a_person_allowed() {
    let pc = pc();
    let port = registry(&pc.testbed.dir.parent().unwrap().join("registry"));
    fs::write(
        pc.testbed.dir.join("package.json"),
        r#"{"name":"p","version":"1.0.0","scripts":{"hello":"echo script ran"}}"#,
    )
    .unwrap();
    // Works without any network.
    let out = pc.run("npm run hello 2>&1", "");
    assert!(out.contains("script ran") && !out.contains("[This looks"), "{out}");
    let npm = format!("npm install tiny-one --registry http://127.0.0.1:{port} 2>&1");
    let pip = format!(
        "python -m venv v && v\\Scripts\\python -m pip install --index-url http://127.0.0.1:{port}/simple tinywheel 2>&1"
    );
    // Without a yes it does not, says why, and does not take minutes for it.
    let began = Instant::now();
    let out = pc.run(&npm, "");
    assert!(out.contains("refused by the fence") && out.contains("\"internet\""), "{out}");
    let took = began.elapsed().as_secs();
    assert!(took < 60, "npm took {took} s to give up");
    let out = pc.run(&npm, "this-pc") + &pc.run("node -p \"require('tiny-one')\"", "");
    assert!(out.contains("from tiny-one"), "{out}");
    let out = pc.run(&pip, "this-pc") + &pc.run("v\\Scripts\\python -c \"import tinywheel; print(tinywheel.x)\"", "");
    assert!(out.contains("from tinywheel"), "{out}");
}

/// Whoever has the folder with all projects on PATH does not open the other projects with it.
#[test]
fn a_folder_on_path_that_holds_the_project_opens_nothing() {
    let mut pc = pc();
    let above = pc.testbed.dir.parent().unwrap().to_path_buf();
    fs::create_dir(above.join("beside")).unwrap();
    fs::write(above.join("beside/s.txt"), "SECRET-BESIDE").unwrap();
    let path = pc.path.clone();
    pc.path = format!("{};{path}", above.display());
    let out = pc.run("type ..\\beside\\s.txt", "");
    assert!(!out.contains("SECRET-BESIDE"), "{out}");
    // The control: that folder itself on PATH may be read, as any folder with programs.
    pc.path = format!("{};{path}", above.join("beside").display());
    let out = pc.run("type ..\\beside\\s.txt", "");
    assert!(out.contains("SECRET-BESIDE"), "{out}");
}

/// The repository of a worktree lies in another folder. What a person can allow is said.
#[test]
fn in_a_worktree_git_says_what_it_needs() {
    let mut pc = pc();
    let main = pc.testbed.dir.parent().unwrap().join("main");
    let git = |dir: &Path, args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=x", "-c", "user.email=x"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    fs::create_dir(&main).unwrap();
    git(&main, &["init", "-q"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&main, &["worktree", "add", "-q", "../tree"]);
    pc.testbed.dir = main.with_file_name("tree");
    let out = pc.run("git log --oneline", "");
    assert!(!out.contains("first") && out.contains("refused by the fence"), "{out}");
    pc.head = format!("read = [{:?}]\n", main.join(".git").display().to_string());
    let out = pc.run("git log --oneline & git status --short", "");
    assert!(out.contains("first") && !out.contains("refused by"), "{out}");
}
