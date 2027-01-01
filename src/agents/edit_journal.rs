//! Opt-in local diagnostic for isolated Studio runs. Never part of telemetry.
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) struct Journal {
    file: File,
    sequence: u64,
}

impl Journal {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let parent = path.parent().ok_or_else(|| io::Error::other("Missing journal folder"))?;
        std::fs::create_dir_all(parent)?;
        if parent.canonicalize()? != parent {
            return Err(io::Error::other("Journal folder must be canonical"));
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        Ok(Self { file: options.open(path)?, sequence: 0 })
    }

    pub(super) fn record(
        &mut self,
        elapsed_ms: u64,
        step: u32,
        event: &str,
        data: &Value,
    ) -> io::Result<()> {
        let utc_ms = SystemTime::now().duration_since(UNIX_EPOCH)
            .map_or(0, |t| t.as_millis().min(u64::MAX as u128) as u64);
        let mut line = serde_json::to_vec(&json!({
            "version":1,"sequence":self.sequence,"timestampUtcMs":utc_ms,
            "elapsedMs":elapsed_ms,"step":step,"event":event,"data":data
        }))?;
        line.push(b'\n');
        self.file.write_all(&line)?;
        self.sequence += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_survives_drop_and_records_edit_parameters_and_terminal_reason() {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!("afs-edit-journal-{}.jsonl", uuid::Uuid::new_v4()));
        let edit = json!({"capability":"creative.edit","arguments":{"operation":{
            "kind":"text","id":"layer-one","style":{"content":"Seed Vault"}
        }}});
        {
            let mut journal = Journal::open(&path).unwrap();
            journal.record(100, 3, "editProposed", &edit).unwrap();
            journal.record(101, 3, "editDispatched", &edit).unwrap();
            journal.record(103, 3, "executionOutcome", &json!({"disposition":"changed"})).unwrap();
            journal.record(107, 3, "stopped", &json!({"message":"Agent reasoning step budget exceeded"})).unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let rows: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0]["data"], edit);
        assert_eq!(rows[1]["sequence"], 1);
        assert_eq!(rows[1]["step"], rows[2]["step"]);
        assert_eq!(rows[3]["data"]["message"], "Agent reasoning step budget exceeded");
        assert!(rows[0]["timestampUtcMs"].as_u64().unwrap() > 0);
        assert!(Journal::open(&path).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_file(path).unwrap();
    }
}
