use crate::{status, APP_ID};
use std::{
    env, fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 1024;
fn path() -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/state")
        })
        .join(APP_ID)
        .join("history.csv")
}
pub(crate) fn read() -> std::io::Result<String> {
    match fs::read_to_string(path()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}
fn append(body: &str, now: u64, battery: u8) -> String {
    let mut lines = body.lines().rev().take(LIMIT - 1).collect::<Vec<_>>();
    lines.reverse();
    let mut out = String::new();
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&format!("{now},{battery}\n"));
    out
}
pub(crate) fn record(battery: u8) -> std::io::Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    status::atomic_write(&path(), append(&read()?, now, battery).as_bytes())
}
#[test]
fn history_rolls_over() {
    let body = append(&"1,23\n".repeat(LIMIT), 2, 22);
    assert_eq!(body.lines().count(), LIMIT);
    assert!(body.ends_with("2,22\n"));
}
