#![windows_subsystem = "windows"]

use serde_json::json;
use std::env::{args, current_dir, var, var_os};
use std::fs;

fn main() {
    let Some(record) = var_os("STAND_IN_RECORD") else {
        return;
    };
    let seen = json!({
        "arguments": args().skip(1).collect::<Vec<_>>(),
        "folder": current_dir().unwrap(),
        "account": var("CLAUDE_CONFIG_DIR").ok(),
    });
    let draft = format!("{}.draft", record.to_string_lossy());
    fs::write(&draft, seen.to_string()).unwrap();
    fs::rename(draft, record).unwrap();
}
