use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;

/// Append-only file of JSON lines. The file of a given process is a witness: a test reads it
/// itself instead of asking the process under test what it did.
pub struct JsonLog {
    file: Mutex<File>,
}

impl JsonLog {
    pub fn open(dir: &Path, name: &str) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(name))?;
        Ok(Self {
            file: Mutex::new(file),
        })
    }

    /// One `write` call per record: an append of this size is atomic, so a reader never sees
    /// half a line and a killed process leaves none.
    pub fn write(&self, value: &Value) -> io::Result<()> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        self.file
            .lock()
            .expect("log mutex poisoned")
            .write_all(&line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_record_is_one_line_and_an_open_appends() {
        let dir = std::env::temp_dir().join(format!("lease-lab-logfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let log = JsonLog::open(&dir, "test.log").unwrap();
        log.write(&json!({ "event": "start" })).unwrap();
        log.write(&json!({ "event": "write", "seq": 1 })).unwrap();
        drop(log);
        let log = JsonLog::open(&dir, "test.log").unwrap();
        log.write(&json!({ "event": "start" })).unwrap();

        let text = std::fs::read_to_string(dir.join("test.log")).unwrap();
        let events: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 3);
        assert_eq!(events[1]["seq"], 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
