//! Try the fence by hand: `fence [--use X] [--read X] [--closed X] [--internet] [--this-pc] [--dir X] [--set A=B] -- <line for cmd>`
//! With `--open` the same without it.

use harewire_core::fence::{Fence, spawn};
use harewire_core::proc::{POLL, clean_env};
use std::{io::Read, os::windows::process::CommandExt, process::Command, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut fence, mut dir, mut line, mut open, mut set) =
        (Fence::default(), std::env::current_dir()?, vec![], false, vec![]);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or("a value is missing");
        match a.as_str() {
            "--use" => fence.work.push(value()?.into()),
            "--read" => fence.read.push(value()?.into()),
            "--closed" => fence.closed.push(value()?.into()),
            "--internet" => fence.network.internet = true,
            "--this-pc" => fence.network.this_pc = true,
            "--dir" => dir = value()?.into(),
            "--set" => set.push(value()?),
            "--open" => open = true,
            "--" => line.extend(args.by_ref()),
            other => return Err(format!("{other}?").into()),
        }
    }
    let line = line.join(" ");
    let mut cmd = Command::new("C:\\Windows\\System32\\cmd.exe");
    clean_env(&mut cmd).current_dir(&dir).raw_arg(format!("/D /S /C \"{line}\""));
    for s in &set {
        let (name, value) = s.split_once('=').ok_or("--set A=B")?;
        cmd.env(name, value);
    }
    let (mut reader, writer) = std::io::pipe()?;
    let began = Instant::now();
    let tree = if open {
        cmd.stdin(std::process::Stdio::null()).stdout(writer.try_clone()?).stderr(writer);
        harewire_core::proc::spawn(&mut cmd)?.into_tree()
    } else {
        let tree = spawn(&cmd, &fence, &writer)?;
        drop(writer);
        tree
    };
    drop(cmd);
    let made = began.elapsed();
    let output = std::thread::spawn(move || {
        let mut all = vec![];
        reader.read_to_end(&mut all).map(|_| all)
    });
    let code = loop {
        if let Some(code) = tree.ended()? {
            break code;
        }
        std::thread::sleep(POLL);
    };
    drop(tree);
    let output = output.join().map_err(|_| "reader")??;
    println!("{}", String::from_utf8_lossy(&output).trim_end());
    println!("[exit {code}, started after {} ms, all {} ms]", made.as_millis(), began.elapsed().as_millis());
    Ok(())
}
