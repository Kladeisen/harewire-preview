//! Turns `page/parts.txt` into the list of files that make up the app's page, so a new file is one line there and nothing here.

use std::{env, fs, path::Path};

fn main() {
    let page = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("page");
    let list = page.join("parts.txt");
    println!("cargo::rerun-if-changed={}", list.display());
    println!("cargo::rerun-if-changed=build.rs");
    let text = fs::read_to_string(&list).unwrap_or_else(|e| panic!("cannot read {}: {e}", list.display()));
    let mut out = String::from("[\n");
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (part, file) = line.split_once(' ').unwrap_or_else(|| panic!("parts.txt: `{line}` is not `part file`"));
        assert!(["css", "scene", "app"].contains(&part), "parts.txt: `{part}` is not css, scene or app");
        let path = page.join(file.trim());
        assert!(path.is_file(), "parts.txt names {}, which is not there", path.display());
        out +=
            &format!("    ({part:?}, {file:?}, include_str!({:?})),\n", path.display().to_string(), file = file.trim());
    }
    let to = Path::new(&env::var("OUT_DIR").expect("cargo sets it")).join("parts.rs");
    fs::write(&to, out + "]\n").unwrap_or_else(|e| panic!("cannot write {}: {e}", to.display()));
}
