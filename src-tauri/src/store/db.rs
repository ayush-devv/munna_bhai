use rusqlite::{params, Connection};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use thiserror::Error;
use tracing::warn;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct MetricRow {
    pub req_id: String,
    pub stage: String,
    pub ms: i64,
    pub ts: i64,
    pub capture_target: Option<String>,
}

pub fn db_path() -> PathBuf {
    let dir = dirs_data();
    std::fs::create_dir_all(&dir).ok();
    dir.join("screen-assistant.sqlite")
}

fn dirs_data() -> PathBuf {
    if let Some(d) = dirs::data_local_dir() {
        return d.join("screen-assistant");
    }
    PathBuf::from(".data")
}

pub fn open() -> Result<Connection, DbError> {
    let path = db_path();
    let conn = Connection::open(path)?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS turns (
          id TEXT PRIMARY KEY, ts INTEGER, hash INTEGER, model TEXT,
          read_line TEXT, ocr_text TEXT, answer TEXT, feedback INTEGER
        );
        CREATE TABLE IF NOT EXISTS metrics (
          req_id TEXT, stage TEXT, ms INTEGER, ts INTEGER, capture_target TEXT
        );
        "#,
    )?;
    Ok(conn)
}

pub fn purge_old(conn: &Connection, days: u32) -> Result<(), DbError> {
    let cutoff = chrono_like_now_secs() - (days as i64) * 86400;
    conn.execute("DELETE FROM turns WHERE ts < ?1", params![cutoff])?;
    Ok(())
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn insert_turn(
    conn: &Connection,
    id: &str,
    hash: u64,
    model: &str,
    read_line: &str,
    ocr_text: &str,
    answer: &str,
) -> Result<(), DbError> {
    conn.execute(
        "INSERT OR REPLACE INTO turns (id, ts, hash, model, read_line, ocr_text, answer, feedback) VALUES (?1,?2,?3,?4,?5,?6,?7,0)",
        params![
            id,
            chrono_like_now_secs(),
            hash as i64,
            model,
            read_line,
            ocr_text,
            answer
        ],
    )?;
    Ok(())
}

pub fn set_feedback(conn: &Connection, id: &str, value: i32) -> Result<(), DbError> {
    conn.execute(
        "UPDATE turns SET feedback = ?1 WHERE id = ?2",
        params![value, id],
    )?;
    Ok(())
}

pub fn spawn_metrics_writer(rx: Receiver<MetricRow>) {
    std::thread::spawn(move || {
        let conn = match open() {
            Ok(c) => c,
            Err(e) => {
                warn!(?e, "metrics db open failed");
                return;
            }
        };
        while let Ok(row) = rx.recv() {
            if let Err(e) = conn.execute(
                "INSERT INTO metrics (req_id, stage, ms, ts, capture_target) VALUES (?1,?2,?3,?4,?5)",
                params![row.req_id, row.stage, row.ms, row.ts, row.capture_target],
            ) {
                warn!(?e, "metric insert failed");
            }
        }
    });
}