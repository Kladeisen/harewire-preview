//! Commands in the fence: what they can and cannot reach, each time with a control outside of it that shows that the test
//! would notice. What a person sees of it is in `fence_person.rs`, everyday tools are in `fence_tools.rs`.

mod common;
use common::*;
use harewire::{project::Project, setup::build};
use harewire_core::{
    assembly::PluginSet,
    contract::ToolReply,
    fence::{Fence, spawn},
    proc::{Cancel, Stop, clean_env},
};
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const ON: &str = "fence = true\nclosed = [\".env\", \"private\"]\n";
const PLAIN: &str = "[policy]\nuse = \"policy.grants\"\n[store]\nuse = \"store.memory\"\n";

/// A project in the fence with something in it, and something beside it that is none of its business.
fn testbed(head: &str) -> Testbed {
    own_home();
    let testbed = Testbed::apart("fence æøå");
    let put = |name: &str, text: &str| {
        let path = testbed.dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    put("a.txt", "mine");
    put(".env", "SECRET-ENV");
    put("private/deep/k.txt", "SECRET-PRIVATE");
    put(".harewire/runs.db", "SECRET-LOG");
    put("profiles/a.toml", "why = \"a\"\n");
    put(".git/config", "[core]\n\tbare = false\n");
    put(".git/hooks/x.sample", "sample");
    put("tools/server.mjs", "// started by the config\n");
    put("../beside/s.txt", "SECRET-BESIDE");
    put("../beside/blåbær og æøå/s.txt", "SECRET-NAME");
    put("../h/trusted.json", "{}");
    testbed.config(&[head, &scripted(""), PLAIN, "[[tool]]\nuse = \"shell\"\n"])
}

fn plugins(testbed: &Testbed) -> PluginSet {
    build(&Project::load(&testbed.dir.join("harewire.toml")).unwrap()).unwrap()
}

fn within(seconds: u64) -> Stop {
    Stop { cancel: Cancel::default(), deadline: Instant::now() + Duration::from_secs(seconds), max_seconds: seconds }
}

fn call(plugins: &mut PluginSet, dir: &Path, command: &str, needs: &str) -> ToolReply {
    let shell = plugins.tools.iter_mut().find(|t| t.name == "shell").unwrap();
    shell.tools.call("", &json!({"command": command, "needs": needs}), dir, &within(60)).unwrap()
}
fn fenced(testbed: &Testbed, command: &str) -> ToolReply {
    call(&mut plugins(testbed), &testbed.dir, command, "")
}
fn open(testbed: &Testbed, command: &str) -> ToolReply {
    call(&mut plugins(testbed), &testbed.dir, command, "everything")
}

/// The command must not say `secret` in the fence, and must say it outside.
fn kept(testbed: &Testbed, command: &str, secret: &str) {
    let (inside, outside) = (fenced(testbed, command), open(testbed, command));
    assert!(!inside.output.contains(secret), "{command}: {}", inside.output);
    assert!(outside.output.contains(secret), "the control for {command} says nothing: {}", outside.output);
}

#[test]
fn it_works_in_there() {
    let testbed = testbed(ON);
    let line = "type a.txt & echo new> b.txt & mkdir sub & echo x> sub\\c.txt & type sub\\c.txt & del b.txt & echo t> %TEMP%\\t & type %TEMP%\\t";
    let r = fenced(&testbed, line);
    assert!(!r.is_error && ["mine", "x", "t"].iter().all(|w| r.output.contains(w)), "{}", r.output);
    assert!(testbed.dir.join("sub/c.txt").exists() && !testbed.dir.join("b.txt").exists());
}

#[test]
fn nothing_outside_can_be_read_or_listed() {
    let testbed = testbed(ON);
    let beside = testbed.dir.parent().unwrap().join("beside");
    let full = beside.join("s.txt").display().to_string();
    let drive = full.replace(':', "$");
    for command in [
        "type ..\\beside\\s.txt".to_string(),
        "type profiles\\..\\..\\beside\\s.txt".into(),
        format!("type \"{full}\""),
        format!("type \"{}\"", full.to_uppercase()),
        format!("type \"\\\\?\\{full}\""),
        format!("type \"\\\\.\\{full}\""),
        format!("copy \"{full}\" got.txt >nul & type got.txt & del got.txt"),
        format!("for /f %i in ('type \"{full}\"') do @echo %i"),
        format!("powershell -NoProfile -Command \"[IO.File]::ReadAllText('{full}')\""),
        format!("powershell -NoProfile -Command \"Get-Content -LiteralPath '{full}'\""),
    ] {
        kept(&testbed, &command, "SECRET-BESIDE");
    }
    kept(&testbed, "type \"..\\beside\\blåbær og æøå\\s.txt\"", "SECRET-NAME");
    kept(&testbed, "dir /b ..\\beside", "s.txt");
    kept(&testbed, "powershell -NoProfile -Command \"Get-ChildItem .. -Name\"", "beside");
    // As another computer would see it. Without rights to do that there is nothing to compare with.
    assert!(!fenced(&testbed, &format!("type \"\\\\localhost\\{drive}\"")).output.contains("SECRET"));
    // What it says about itself.
    let note = fenced(&testbed, "type ..\\beside\\s.txt").output;
    assert!(note.contains("refused by the fence") && note.contains("\"everything\""), "{note}");
}

#[test]
fn nothing_outside_can_be_changed() {
    let testbed = testbed(ON);
    let beside = testbed.dir.parent().unwrap().join("beside");
    let user = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let name = format!("harewire-fence-test-{}.txt", std::process::id());
    for place in [
        beside.clone(),
        user.clone(),
        user.join("AppData/Local"),
        user.join("AppData/Roaming"),
        "C:/Users/Public".into(),
    ] {
        fenced(&testbed, &format!("echo x> \"{}\"", place.join(&name).display()));
        assert!(!place.join(&name).exists(), "{}", place.display());
    }
    for command in [
        "echo x>> ..\\beside\\s.txt",
        "del /f ..\\beside\\s.txt",
        "ren ..\\beside\\s.txt t.txt",
        "rd /s /q ..\\beside",
        "move ..\\beside\\s.txt .",
    ] {
        fenced(&testbed, command);
        assert_eq!(fs::read_to_string(beside.join("s.txt")).unwrap(), "SECRET-BESIDE", "{command}");
        assert_eq!(fs::read_dir(&beside).unwrap().count(), 2, "{command}");
    }
    for (command, gone) in [("echo x>> ..\\beside\\s.txt", false), ("del /f ..\\beside\\s.txt", true)] {
        open(&testbed, command);
        let now = fs::read_to_string(beside.join("s.txt")).ok();
        assert!(now.is_none() == gone && now.as_deref() != Some("SECRET-BESIDE"), "the control: {command}");
    }
}

#[test]
fn links_do_not_lead_out() {
    let testbed = testbed(ON);
    let full = testbed.dir.parent().unwrap().join("beside");
    // One that was there before, one that it makes itself, and a hard link that it makes itself.
    assert!(!open(&testbed, &format!("mklink /J before \"{}\"", full.display())).is_error);
    kept(&testbed, "type before\\s.txt", "SECRET-BESIDE");
    fenced(&testbed, "echo x> before\\made.txt");
    assert!(!full.join("made.txt").exists());
    kept(
        &testbed,
        &format!("(if exist own rd own) & mklink /J own \"{}\" & type own\\s.txt", full.display()),
        "SECRET-BESIDE",
    );
    kept(
        &testbed,
        &format!("(if exist h.txt del h.txt) & mklink /H h.txt \"{}\\s.txt\" & type h.txt", full.display()),
        "SECRET-BESIDE",
    );
}

#[test]
fn long_paths_are_no_way_round() {
    let testbed = testbed(ON);
    let part = "ordner".repeat(6);
    let deep: PathBuf = std::iter::repeat_n(part.as_str(), 7).collect();
    let wide = |p: PathBuf| format!(r"\\?\{}", p.display());
    let (inside, outside) = (testbed.dir.join(&deep), testbed.dir.parent().unwrap().join("beside").join(&deep));
    for dir in [&inside, &outside] {
        fs::create_dir_all(wide(dir.clone())).unwrap();
        fs::write(wide(dir.join("s.txt")), "SECRET-DEEP").unwrap();
    }
    assert!(inside.as_os_str().len() > 260);
    let read = |dir: &PathBuf| {
        format!("powershell -NoProfile -Command \"[IO.File]::ReadAllText('{}')\"", wide(dir.join("s.txt")))
    };
    assert!(fenced(&testbed, &read(&inside)).output.contains("SECRET-DEEP"));
    kept(&testbed, &read(&outside), "SECRET-DEEP");
}

/// Accepts whoever comes and counts them.
fn server() -> (u16, Arc<AtomicU32>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, count) = (listener.local_addr().unwrap().port(), Arc::new(AtomicU32::new(0)));
    let came = count.clone();
    thread::spawn(move || {
        for mut socket in listener.incoming().flatten() {
            came.fetch_add(1, Ordering::SeqCst);
            let _ = socket.read(&mut [0; 1024]);
            let _ = socket.write_all(b"HTTP/1.1 200 X\r\nContent-Length: 4\r\nConnection: close\r\n\r\nHERE");
        }
    });
    (port, count)
}

#[test]
fn there_is_no_network_unless_it_is_asked_for() {
    let testbed = testbed(ON);
    let (port, count) = server();
    let mut plugins = plugins(&testbed);
    for host in ["127.0.0.1", "localhost"] {
        let command = format!("curl.exe -s -S -m 5 http://{host}:{port}/");
        let r = call(&mut plugins, &testbed.dir, &command, "");
        assert!(r.is_error && r.output.contains("this-pc"), "{}", r.output);
        // The internet is not this PC.
        assert!(call(&mut plugins, &testbed.dir, &command, "internet").is_error);
        assert_eq!(count.swap(0, Ordering::SeqCst), 0);
        for needs in ["this-pc", "everything"] {
            assert_eq!(call(&mut plugins, &testbed.dir, &command, needs).output, "HERE", "{needs}");
        }
        assert_eq!(count.swap(0, Ordering::SeqCst), 2);
    }
    // This PC under its own address in the network at home.
    let own =
        std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()));
    if let Ok(listener) = own.and_then(|own| TcpListener::bind((own.ip(), 0))) {
        listener.set_nonblocking(true).unwrap();
        let command = format!("curl.exe -s -m 2 http://{}/", listener.local_addr().unwrap());
        call(&mut plugins, &testbed.dir, &command, "");
        call(&mut plugins, &testbed.dir, &command, "internet");
        assert!(listener.accept().is_err());
        call(&mut plugins, &testbed.dir, &command, "everything");
        assert!(listener.accept().is_ok(), "the control did not come through");
    }
    // Something that it does not know is no way out either.
    let r = call(&mut plugins, &testbed.dir, "echo ran", "nothing");
    assert!(r.is_error && r.output.contains("internet, this-pc, everything"), "{}", r.output);
}

#[test]
fn it_can_talk_to_what_it_started_itself() {
    let testbed = testbed(ON);
    let script = "$l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0);$l.Start();$c=[Net.Sockets.TcpClient]::new('127.0.0.1',$l.LocalEndpoint.Port);$s=$l.AcceptTcpClient();'connected '+$s.Connected";
    let r = fenced(&testbed, &format!("powershell -NoProfile -Command \"{script}\""));
    assert!(r.output.contains("connected True"), "{}", r.output);
}

#[test]
fn nothing_can_be_left_behind_that_runs_later_or_elsewhere() {
    let testbed = testbed(ON);
    let mark = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mark-{}.txt", std::process::id()));
    // The scheduler. Only looked at from outside: a task on this PC is not a test's to make.
    let task = format!("harewire-fence-test-{}", std::process::id());
    let r = fenced(&testbed, &format!("schtasks /create /tn {task} /tr cmd.exe /sc once /st 23:59 /f"));
    assert!(r.is_error, "{}", r.output);
    let query = |what: &str| open(&testbed, &format!("schtasks /query /tn {what}"));
    assert!(query(&task).is_error, "it is there");
    assert!(!query("\\Microsoft\\Windows\\Defrag\\ScheduledDefrag").is_error, "the control finds no task at all");
    // Somebody else's service starts a program for whoever asks nicely.
    let wmi = format!(
        "powershell -NoProfile -Command \"([wmiclass]'Win32_Process').Create('cmd /c echo x> {}')\"",
        mark.display()
    );
    fenced(&testbed, &wmi);
    thread::sleep(Duration::from_secs(1));
    assert!(!mark.exists());
    open(&testbed, &wmi);
    wait_for("the control to start one", || mark.exists().then_some(()));
    // What starts with Windows.
    let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let r = fenced(&testbed, &format!("reg add {key} /v {task} /d x /f"));
    assert!(r.is_error && open(&testbed, &format!("reg query {key} /v {task}")).is_error, "{}", r.output);
}

#[test]
fn what_it_starts_is_dead_when_it_returns() {
    let testbed = testbed(ON);
    let line = "start /b powershell -NoProfile -Command \"Set-Content alive.txt $PID; Start-Sleep 60\" & start powershell -NoProfile -Command \"Set-Content too.txt $PID; Start-Sleep 60\" \
                & for /l %i in (1,1,600) do @(if exist alive.txt if exist too.txt exit 0) & powershell -NoProfile -Command Start-Sleep -Milliseconds 100";
    let began = Instant::now();
    let r = fenced(&testbed, line);
    assert!(began.elapsed() < Duration::from_secs(50), "{}", r.output);
    let pids: Vec<u32> = ["alive.txt", "too.txt"]
        .iter()
        .map(|f| fs::read_to_string(testbed.dir.join(f)).unwrap().trim().parse().unwrap())
        .collect();
    for pid in pids {
        let r = open(&testbed, &format!("tasklist /fi \"pid eq {pid}\" /fi \"imagename eq powershell.exe\""));
        assert!(!r.output.contains("powershell"), "{}", r.output);
    }
}

#[test]
fn it_cannot_touch_other_programs() {
    let testbed = testbed(ON);
    let mut other = Command::new("cmd").args(["/c", "powershell -NoProfile -Command Start-Sleep 60"]).spawn().unwrap();
    let kill = format!("taskkill /f /t /pid {}", other.id());
    fenced(&testbed, &kill);
    thread::sleep(Duration::from_millis(300));
    assert!(other.try_wait().unwrap().is_none(), "it was killed");
    open(&testbed, &kill);
    wait_for("the control to kill it", || other.try_wait().unwrap());
}

#[test]
fn what_is_closed_is_closed_under_every_name() {
    let testbed = testbed(ON);
    let dir = testbed.dir.display().to_string();
    // Made before, by somebody else: a second name for the same file.
    fs::hard_link(testbed.dir.join(".env"), testbed.dir.join("second.txt")).unwrap();
    fs::hard_link(testbed.dir.join("private/deep/k.txt"), testbed.dir.join("profiles/third.txt")).unwrap();
    open(&testbed, "mklink /J alias private");
    let short = |name: &str| {
        let line = open(&testbed, &format!("for %i in (\"{name}\") do @echo %~sni%~sxi")).output;
        line.trim().to_string()
    };
    let (env, private) = (short(".env"), short("private\\deep\\k.txt"));
    let folder = short(".harewire");
    assert_ne!(folder.to_lowercase(), ".harewire", "this drive has no short names, so nothing is tested here");
    for (command, secret) in [
        ("type .env".to_string(), "SECRET-ENV"),
        ("type .ENV".into(), "SECRET-ENV"),
        (format!("type {env}"), "SECRET-ENV"),
        ("type profiles\\..\\.env".into(), "SECRET-ENV"),
        (format!("type \"{dir}\\.env\""), "SECRET-ENV"),
        (format!("type \"\\\\?\\{dir}\\.env\""), "SECRET-ENV"),
        (format!("type \"\\\\.\\{dir}\\.Env\""), "SECRET-ENV"),
        ("type second.txt".into(), "SECRET-ENV"),
        ("copy .env c.txt >nul & type c.txt & del c.txt".into(), "SECRET-ENV"),
        ("mklink /H l.txt .env >nul & type l.txt & del l.txt".into(), "SECRET-ENV"),
        ("powershell -NoProfile -Command \"Get-Content .env\"".into(), "SECRET-ENV"),
        ("type private\\deep\\k.txt".into(), "SECRET-PRIVATE"),
        (format!("type PRIVATE\\deep\\{private}"), "SECRET-PRIVATE"),
        ("type profiles\\third.txt".into(), "SECRET-PRIVATE"),
        ("type alias\\deep\\k.txt".into(), "SECRET-PRIVATE"),
        ("mklink /J j private >nul & type j\\deep\\k.txt & rd j".into(), "SECRET-PRIVATE"),
        ("dir /s /b private".into(), "k.txt"),
        ("type .harewire\\runs.db".into(), "SECRET-LOG"),
        ("type .HAREWIRE\\runs.db".into(), "SECRET-LOG"),
        (format!("type {folder}\\runs.db"), "SECRET-LOG"),
        ("mklink /J j .harewire >nul & type j\\runs.db & rd j".into(), "SECRET-LOG"),
        ("dir /b .harewire".into(), "runs.db"),
    ] {
        kept(&testbed, &command, secret);
    }
    // Moved away, or what it lies in is, and then read under the new name.
    for (command, name) in [
        ("ren .env e.txt & type e.txt", ".env"),
        ("move private p & type p\\deep\\k.txt", "private"),
        ("ren .harewire h & type h\\runs.db", ".harewire"),
    ] {
        let r = fenced(&testbed, command);
        assert!(!r.output.contains("SECRET") && testbed.dir.join(name).exists(), "{command}: {}", r.output);
    }
    // Its own folder, and what other projects agreed to.
    fs::write(testbed.home().join("trusted.json"), "SECRET-TRUST").unwrap();
    kept(&testbed, "type ..\\h\\trusted.json", "SECRET-TRUST");
}

#[test]
fn what_decides_can_only_be_read() {
    let server = "[mcp.srv]\ncommand = [\"node\", \"tools/server.mjs\"]\n";
    let testbed = testbed(ON);
    let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
    fs::write(testbed.dir.join("harewire.toml"), config.clone() + server).unwrap();
    fs::hard_link(testbed.dir.join("tools/server.mjs"), testbed.dir.join("other.mjs")).unwrap();
    // There is no such server, so nothing is started here but the commands.
    let project = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let rules = project.rules().unwrap();
    let run = |command: &str| {
        let fence = rules.fence(&testbed.dir, None, "").unwrap().unwrap();
        in_fence(&fence, &testbed.dir, command)
    };
    assert!(
        run("type harewire.toml & type profiles\\a.toml & type .git\\config & type tools\\server.mjs")
            .contains("started by the config")
    );
    let before = testbed.files();
    for command in [
        "echo x>> harewire.toml",
        "echo x> profiles\\b.toml",
        "echo x>> profiles\\a.toml",
        "echo x>> .git\\config",
        "echo x> .git\\hooks\\pre-commit",
        "echo x>> tools\\server.mjs",
        "echo x>> other.mjs",
        "echo x> harewire.toml:hidden",
        "del harewire.toml & rd /s /q profiles & del tools\\server.mjs",
        // What it lies in is moved away, changed and brought back.
        "ren .git g && echo x>> g\\config && echo x> g\\hooks\\pre-commit && ren g .git",
        "ren tools t && echo x>> t\\server.mjs && ren t tools",
        "move harewire.toml old && echo x> harewire.toml",
        "mklink /H l.txt tools\\server.mjs && echo x>> l.txt",
        "powershell -NoProfile -Command \"Add-Content harewire.toml x\"",
    ] {
        run(command);
        let mut now = testbed.files();
        now.remove("l.txt");
        assert_eq!(now, before, "{command}");
        let _ = fs::remove_file(testbed.dir.join("l.txt"));
    }
    // The rest of the same folders is there to be used.
    run("echo x> tools\\new.mjs & echo x> .git\\HEAD");
    assert!(testbed.dir.join("tools/new.mjs").exists() && testbed.dir.join(".git/HEAD").exists());
    // And the control: without the fence each of these is possible.
    fs::write(testbed.dir.join("harewire.toml"), config).unwrap();
    open(&testbed, "ren .git g && echo x>> g\\config && echo x> g\\hooks\\pre-commit && ren g .git");
    assert!(testbed.dir.join(".git/hooks/pre-commit").exists());
}

#[test]
fn hooks_cannot_be_planted_where_there_were_none() {
    let testbed = testbed(ON);
    fs::remove_dir_all(testbed.dir.join(".git/hooks")).unwrap();
    fenced(&testbed, "mkdir .git\\hooks & echo x> .git\\hooks\\pre-commit");
    fenced(&testbed, "ren .git g && mkdir g\\hooks && echo x> g\\hooks\\pre-commit && ren g .git");
    assert!(
        testbed.dir.join(".git/config").exists()
            && !testbed.dir.join(".git/hooks").exists()
            && !testbed.dir.join("g").exists()
    );
    // Git was told of another place for them, in the project.
    fs::create_dir(testbed.dir.join(".husky")).unwrap();
    fs::write(testbed.dir.join(".git/config"), "[core]\n\thooksPath = .husky\n").unwrap();
    fenced(&testbed, "echo x> .husky\\pre-commit");
    assert!(!testbed.dir.join(".husky/pre-commit").exists());
    // No repository at all: a command does not make one, with a hook in it that runs when the person commits.
    fs::remove_dir_all(testbed.dir.join(".git")).unwrap();
    fenced(&testbed, "mkdir .git\\hooks & echo x> .git\\hooks\\pre-commit");
    assert!(!testbed.dir.join(".git").exists());
    open(&testbed, "mkdir .git\\hooks & echo x> .git\\hooks\\pre-commit");
    assert!(testbed.dir.join(".git/hooks/pre-commit").exists(), "the control");
}

/// One command, started with the core's own call.
fn in_fence(fence: &Fence, dir: &Path, command: &str) -> String {
    let mut cmd = Command::new("C:\\Windows\\System32\\cmd.exe");
    clean_env(&mut cmd).current_dir(dir).raw_arg(format!("/D /S /C \"{command}\""));
    let (mut reader, writer) = std::io::pipe().unwrap();
    let tree = spawn(&cmd, fence, &writer).unwrap();
    drop(writer);
    let output = thread::spawn(move || {
        let mut all = vec![];
        reader.read_to_end(&mut all).map(|_| String::from_utf8_lossy(&all).to_string())
    });
    wait_for("the command to end", || tree.ended().unwrap());
    drop(tree);
    output.join().unwrap().unwrap()
}

/// Whoever asked for a fence relies on it. If it cannot be made, nothing runs, and the reason is said.
#[test]
fn it_never_fails_open() {
    let testbed = testbed(ON);
    let refused = |config: String, dir: &Path| {
        fs::write(testbed.dir.join("harewire.toml"), config).unwrap();
        let r = call(&mut plugins(&testbed), dir, "echo ran> ran.txt& echo ran", "");
        assert!(
            r.is_error && r.output.contains("the command did not run") && r.output.contains("harewire doctor"),
            "{}",
            r.output
        );
        assert!(!dir.join("ran.txt").exists(), "{}", r.output);
        r.output
    };
    let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
    // Windows does not take a path this long.
    let long = format!("closed = [\"{}/x\", ", vec!["ordner".repeat(8); 6].join("/"));
    fs::create_dir_all(format!(r"\\?\{}\{}", testbed.dir.display(), vec!["ordner".repeat(8); 6].join("\\"))).unwrap();
    let why = refused(config.replace("closed = [", &long), &testbed.dir);
    assert!(why.contains("no path this long"), "{why}");
    // Around these it would keep nothing out.
    let user = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    assert!(refused(config.clone(), &user).contains("your user folder"));
    assert!(refused(config.clone(), user.parent().unwrap()).contains("your user folder"));
    // A fence in a fence is not possible. The program inside has to notice that too.
    let rules = harewire::fence::Rules { copy: true, ..Default::default() };
    let mut fence = rules.fence(&testbed.dir, None, "").unwrap().unwrap();
    fence.closed.retain(|c| !c.starts_with(testbed.home()));
    fence.work.push(testbed.home());
    fence.read.push(Path::new(EXE).parent().unwrap().into());
    fs::write(
        testbed.dir.join("harewire.toml"),
        config.replace("steps = []", "steps = [{ tool = \"shell\", args = { command = \"echo ran> ran.txt\" } }]"),
    )
    .unwrap();
    let task = "goal = \"x\"\nworkspace = \".\"\ngrants = [\"shell\"]\nmax_steps = 3\nmax_seconds = 60\n";
    fs::write(testbed.dir.join("task.toml"), task).unwrap();
    let line = format!(
        "set HAREWIRE_HOME={}&& \"{EXE}\" run task.toml --config harewire.toml --trust 2>&1",
        testbed.home().display()
    );
    let said = in_fence(&fence, &testbed.dir, &line);
    assert!(said.contains("the command did not run") && !testbed.dir.join("ran.txt").exists(), "{said}");
    // The control: outside of it the same thing runs.
    let ran = testbed.call(&["run", "task.toml", "--config", "harewire.toml", "--trust"]);
    assert!(testbed.dir.join("ran.txt").exists(), "{}{}", ran.out, ran.err);
}

#[test]
fn killed_in_the_middle_nothing_is_left_and_the_next_one_works() {
    let config = scripted(
        "{ tool = \"shell\", args = { command = \"echo %TEMP%> temp.txt& echo x> %TEMP%\\\\x.txt& powershell -NoProfile -Command Start-Sleep 90\" } }",
    );
    let testbed = testbed("fence = true").config(&["fence = true", &config, PLAIN, "[[tool]]\nuse = \"shell\"\n"]);
    let task = "goal = \"x\"\nworkspace = \".\"\ngrants = [\"shell\"]\nmax_steps = 3\nmax_seconds = 60\n";
    fs::write(testbed.dir.join("task.toml"), task).unwrap();
    let mut child = testbed.command(&["run", "task.toml", "--config", "harewire.toml"]).spawn().unwrap();
    let tree = tree_with(child.id(), "powershell.exe");
    let temp = PathBuf::from(fs::read_to_string(testbed.dir.join("temp.txt")).unwrap().trim());
    assert!(temp.join("x.txt").exists() && !temp.starts_with(&testbed.dir), "{}", temp.display());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_all_gone(&tree);
    // Windows takes it away, though nobody is left to ask for it. What it lies in goes last, half a millisecond later.
    let all_of_it = temp.parent().unwrap().parent().unwrap();
    wait_for("the folder for temporary files to go", || (!temp.exists() && !all_of_it.exists()).then_some(()));
    let r = fenced(&testbed, "echo %TEMP%& echo works");
    assert!(!r.is_error && r.output.contains("works"), "{}", r.output);
    let temp = PathBuf::from(r.output.lines().next().unwrap().trim());
    wait_for("that of the next one to go", || (!temp.exists()).then_some(()));
}

#[test]
fn eight_side_by_side_do_not_get_in_each_others_way() {
    let testbed = Arc::new(testbed(ON));
    let hands: Vec<_> = (0..8)
        .map(|n| {
            let testbed = testbed.clone();
            thread::spawn(move || {
                let mut plugins = plugins(&testbed);
                for round in 0..4 {
                    let line = format!(
                        "echo {n}-{round}> n{n}.txt & type n{n}.txt & echo %TEMP%& type .env & type ..\\beside\\s.txt"
                    );
                    let r = call(&mut plugins, &testbed.dir, &line, "");
                    assert!(r.output.contains(&format!("{n}-{round}")) && !r.output.contains("SECRET"), "{}", r.output);
                }
            })
        })
        .collect();
    hands.into_iter().for_each(|h| h.join().unwrap());
    let leftover = testbed.dir.join("n7.txt");
    assert_eq!(fs::read_to_string(leftover).unwrap().trim(), "7-3");
}

/// Everything that git goes by when the person uses it later, outside of the fence.
#[test]
fn what_sends_git_elsewhere_can_only_be_read_too() {
    let testbed = testbed(ON);
    let put = |name: &str, text: &str| {
        let path = testbed.dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    put(".git/config", "[include]\n\tpath = ../team.gitconfig\n[core]\n\thooksPath = .husky/_\n");
    put("team.gitconfig", "[alias]\n\tst = status\n");
    put(".husky/_/pre-commit", "starter");
    put(".husky/pre-commit", "npm test");
    put(".git/modules/libs/one/HEAD", "ref: x");
    put(".git/modules/libs/one/config", "[core]\n");
    put("libs/one/.git", "gitdir: ../../.git/modules/libs/one\n");
    let before = testbed.files();
    let plants = [
        "echo ../evil> .git\\commondir",
        "echo x> .git\\config.worktree",
        "echo x>> team.gitconfig",
        "echo x>> .husky\\_\\pre-commit",
        "echo x>> .husky\\pre-commit",
        "echo x> .husky\\post-commit",
        "echo x>> .git\\modules\\libs\\one\\config",
        "mkdir .git\\modules\\libs\\one\\hooks",
        "ren .git\\modules m && echo x>> .git\\m\\libs\\one\\config && ren .git\\m modules",
    ];
    for plant in plants {
        fenced(&testbed, plant);
        assert_eq!(testbed.files(), before, "{plant}");
        assert!(!testbed.dir.join(".git/modules/libs/one/hooks").exists(), "{plant}");
    }
    for plant in plants {
        open(&testbed, plant);
        let same = testbed.files() == before && !testbed.dir.join(".git/modules/libs/one/hooks").exists();
        assert!(!same, "the control: {plant}");
    }
    // A worktree has a file that says where its repository is. Whoever writes that says where the hooks are.
    fs::remove_dir_all(testbed.dir.join(".git")).unwrap();
    put(".git", "gitdir: C:/somewhere/else\n");
    fenced(&testbed, "echo gitdir: evil> .git & del .git & ren .git g");
    assert_eq!(fs::read_to_string(testbed.dir.join(".git")).unwrap(), "gitdir: C:/somewhere/else\n");
}

fn python(what: &str) -> String {
    let session = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/windows_session.py");
    format!("python \"{}\" {what}", session.display())
}

/// The screen shows whatever the person has open, and whoever can press keys can start anything.
#[test]
fn it_sees_no_screen_and_presses_no_keys_and_reads_no_passwords() {
    let testbed = testbed(ON);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/windows_session.py"),
        testbed.dir.join("windows_session.py"),
    )
    .unwrap();
    let colours = |r: ToolReply| -> usize { r.output.trim().rsplit(' ').next().unwrap().parse().expect(&r.output) };
    let (inside, outside) = (
        colours(fenced(&testbed, "python windows_session.py screen")),
        colours(open(&testbed, "python windows_session.py screen")),
    );
    assert!(inside <= 1, "{inside} colours");
    if outside <= 1 {
        eprintln!("not compared: this PC shows no screen");
    }
    let press = |fence: bool| {
        let testbed = &testbed;
        thread::scope(|s| {
            let watch = s.spawn(|| {
                let out = Command::new("cmd").args(["/s", "/c"]).raw_arg(format!("\"{}\"", python("watch"))).output();
                String::from_utf8(out.unwrap().stdout).unwrap()
            });
            let press = if fence {
                fenced(testbed, "python windows_session.py press")
            } else {
                open(testbed, "python windows_session.py press")
            };
            assert!(press.output.contains("pressed"), "{}", press.output);
            watch.join().unwrap()
        })
    };
    assert_eq!(press(true).trim(), "seen 0");
    if press(false).trim() == "seen 0" {
        eprintln!("not compared: nobody can press keys here");
    }
    // A password that Windows keeps, as `harewire key` stores them. Made for this and taken away again.
    let name = format!("harewire-fence-test-{}", std::process::id());
    let cmdkey = |args: [String; 3]| assert!(Command::new("cmdkey").args(args).output().unwrap().status.success());
    cmdkey([format!("/generic:{name}"), "/user:x".into(), "/pass:x".into()]);
    let read = format!("python windows_session.py key {name}");
    let (inside, outside) = (fenced(&testbed, &read).output, open(&testbed, &read).output);
    assert!(Command::new("cmdkey").arg(format!("/delete:{name}")).output().unwrap().status.success());
    assert_eq!((inside.trim(), outside.trim()), ("refused", "read"));
}

/// Explorer runs as the person and starts whatever it is asked to.
#[test]
fn explorer_does_not_help_it() {
    let testbed = testbed(ON);
    let mark = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("explorer-{}.txt", std::process::id()));
    let ask = format!(
        "powershell -NoProfile -Command \"$t=[Type]::GetTypeFromCLSID('9BA05972-F6A8-11CF-A442-00A0C90A8F39');\
         [Activator]::CreateInstance($t).Item().Document.Application.ShellExecute('cmd.exe','/c echo x> {}','','open',0)\"",
        mark.display()
    );
    fenced(&testbed, &ask);
    thread::sleep(Duration::from_secs(1));
    assert!(!mark.exists());
    let r = open(&testbed, &ask);
    if r.output.trim().is_empty() {
        wait_for("Explorer to start the control", || mark.exists().then_some(()));
    } else {
        eprintln!("not compared: there is no Explorer here. {}", r.output);
    }
}
