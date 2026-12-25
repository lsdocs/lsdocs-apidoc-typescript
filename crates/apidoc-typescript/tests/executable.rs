//! The `lsdocs-apidoc-typescript` executable.
#![allow(clippy::unwrap_used)]

use std::process::Command;

#[test]
fn executable_reports_its_protocol() {
    let out = Command::new(env!("CARGO_BIN_EXE_lsdocs-apidoc-typescript"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let out = String::from_utf8(out.stdout).unwrap();
    // The plugin's own name (`Plugin::new`), not the builtin's.
    assert!(out.starts_with("apidoc-ts "), "{out}");
    assert!(out.contains("protocol 0.10.1"), "{out}");
}
