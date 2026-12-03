//! SQLite persistence. One thread owns the only connection; everyone else sends `DbMsg`s.
//! Text only — no image bytes are ever written.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::Duration;

use rusqlite::{params, Connection};
use serde::Serialize;
use thiserror::Error;
use tracing::{info, warn};

#[derive(Debug, Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetricRow {
    pub req_id: String,
    pub stage: String,
    pub ms: i64,
    pub target: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TurnRow {
    pub id: String,
    pub hash: u64,
    pub model: String,
    pub question: String,
    pub read_line: String,
    pub ocr_text: Option<String>,
    pub answer: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HistoryItem {
    pub id: String,
    pub ts: i64,
    pub model: String,
    pub question: String,
    pub read_line: String,
    pub answer: String,
    pub feedback: i32,
}

pub enum DbMsg {
    Metric(MetricRow),
    Turn(TurnRow),
    Feedback {
        id: String,
        value: i32,
    },
    History {
        limit: u32,
        reply: tokio::sync::oneshot::Sender<Vec<HistoryItem>>,
    },
    Purge,
}

/// Cheap, cloneable, never blocks the caller (drops on overflow).
#[derive(Clone)]
pub struct DbHandle {
    tx: Option<SyncSender<DbMsg>>,
}

impl DbHandle {
    /// A handle that discards everything (tests, or when the DB can't be opened).
    pub fn disabled() -> Self {
        Self { tx: None }
    }

    pub fn send(&self, msg: DbMsg) {
        let Some(tx) = &self.tx else { return };
        match tx.try_send(msg) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => warn!("db queue full; dropping write"),
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    pub fn metric(&self, req_id: &str, stage: &str, ms: u64, target: &str, detail: Option<String>) {
        self.send(DbMsg::Metric(MetricRow {
            req_id: req_id.to_string(),
            stage: stage.to_string(),
            ms: ms as i64,
            target: target.to_string(),
            detail,
        }));
    }

    pub async fn history(&self, limit: u32) -> Vec<HistoryItem> {
        let (reply, rx) = tokio::sync::oneshot::channel();
        self.send(DbMsg::History { limit, reply });
        rx.await.unwrap_or_default()
    }
}

pub fn default_path(data_dir: &Path) -> PathBuf {
    data_dir.join("screen-assistant.sqlite")
}

/// Opens the DB, purges old rows, and starts the writer thread (+ a daily purge tick).
pub fn spawn(path: PathBuf, purge_days: u32) -> DbHandle {
    let (tx, rx) = mpsc::sync_channel::<DbMsg>(512);
    let conn = match path
        .parent()
        .map(std::fs::create_dir_all)
        .transpose()
        .map_err(DbError::from)
        .and_then(|_| open(&path))
    {
        Ok(c) => c,
        Err(e) => {
            warn!(%e, path = %path.display(), "database unavailable; history and metrics disabled");
            return DbHandle::disabled();
        }
    };
    info!(path = %path.display(), "database ready");
    let purge_tx = tx.clone();
    std::thread::Builder::new()
        .name("db-writer".into())
        .spawn(move || run(conn, rx, purge_days))
        .ok();
    std::thread::Builder::new()
        .name("db-purge".into())
        .spawn(move || loop {
            if purge_tx.send(DbMsg::Purge).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_secs(24 * 3600));
        })
        .ok();
    DbHandle { tx: Some(tx) }
}

fn run(conn: Connection, rx: Receiver<DbMsg>, purge_days: u32) {
    while let Ok(msg) = rx.recv() {
        let r = handle(&conn, msg, purge_days, now_secs());
        if let Err(e) = r {
            warn!(%e, "db write failed");
        }
    }
}

pub fn handle(conn: &Connection, msg: DbMsg, purge_days: u32, now: i64) -> Result<(), DbError> {
    match msg {
        DbMsg::Metric(m) => {
            conn.execute(
                "INSERT INTO metrics (req_id, stage, ms, ts, capture_target, detail) VALUES (?1,?2,?3,?4,?5,?6)",
                params![m.req_id, m.stage, m.ms, now, m.target, m.detail],
            )?;
        }
        DbMsg::Turn(t) => {
            conn.execute(
                "INSERT OR REPLACE INTO turns (id, ts, hash, model, question, read_line, ocr_text, answer, feedback)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0)",
                params![t.id, now, t.hash as i64, t.model, t.question, t.read_line, t.ocr_text, t.answer],
            )?;
        }
        DbMsg::Feedback { id, value } => {
            conn.execute(
                "UPDATE turns SET feedback = ?1 WHERE id = ?2",
                params![value.signum(), id],
            )?;
        }
        DbMsg::History { limit, reply } => {
            let mut stmt = conn.prepare_cached(
                "SELECT id, ts, model, question, read_line, answer, feedback FROM turns ORDER BY ts DESC, rowid DESC LIMIT ?1",
            )?;
            let rows = stmt
                .query_map(params![limit.min(200)], |r| {
                    Ok(HistoryItem {
                        id: r.get(0)?,
                        ts: r.get(1)?,
                        model: r.get(2)?,
                        question: r.get(3)?,
                        read_line: r.get(4)?,
                        answer: r.get(5)?,
                        feedback: r.get(6)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let _ = reply.send(rows);
        }
        DbMsg::Purge => {
            let cutoff = now - purge_days as i64 * 86_400;
            let t = conn.execute("DELETE FROM turns WHERE ts < ?1", params![cutoff])?;
            let m = conn.execute("DELETE FROM metrics WHERE ts < ?1", params![cutoff])?;
            if t + m > 0 {
                info!(turns = t, metrics = m, "purged old rows");
            }
        }
    }
    Ok(())
}

pub fn open(path: &Path) -> Result<Connection, DbError> {
    let conn = Connection::open(path)?;
    init(&conn)?;
    Ok(conn)
}

pub fn init(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        CREATE TABLE IF NOT EXISTS turns (
          id TEXT PRIMARY KEY, ts INTEGER NOT NULL, hash INTEGER, model TEXT,
          question TEXT NOT NULL DEFAULT '', read_line TEXT, ocr_text TEXT, answer TEXT,
          feedback INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS turns_ts ON turns(ts);
        CREATE TABLE IF NOT EXISTS metrics (
          req_id TEXT, stage TEXT, ms INTEGER, ts INTEGER NOT NULL, capture_target TEXT, detail TEXT
        );
        CREATE INDEX IF NOT EXISTS metrics_ts ON metrics(ts);
        "#,
    )?;
    // Migrate DBs created by the pre-remediation schema.
    for (table, col, decl) in [
        ("turns", "question", "TEXT NOT NULL DEFAULT ''"),
        ("metrics", "detail", "TEXT"),
    ] {
        let exists: bool = conn
            .prepare(&format!(
                "SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"
            ))?
            .exists(params![col])?;
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl};"))?;
        }
    }
    Ok(())
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        init(&c).unwrap();
        c
    }

    fn turn(id: &str) -> DbMsg {
        DbMsg::Turn(TurnRow {
            id: id.into(),
            hash: u64::MAX, // must survive the i64 cast
            model: "m".into(),
            question: "".into(),
            read_line: "r".into(),
            ocr_text: None,
            answer: "a".into(),
        })
    }

    fn count(c: &Connection, table: &str) -> i64 {
        c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn purge_removes_old_turns_and_metrics() {
        let c = mem();
        let day = 86_400;
        let now = 100 * day;
        handle(&c, turn("old"), 7, now - 8 * day).unwrap();
        handle(&c, turn("new"), 7, now - day).unwrap();
        let metric = |ts| {
            handle(
                &c,
                DbMsg::Metric(MetricRow {
                    req_id: "x".into(),
                    stage: "capture".into(),
                    ms: 5,
                    target: "display".into(),
                    detail: None,
                }),
                7,
                ts,
            )
            .unwrap()
        };
        metric(now - 30 * day);
        metric(now);
        handle(&c, DbMsg::Purge, 7, now).unwrap();
        assert_eq!(count(&c, "turns"), 1);
        assert_eq!(count(&c, "metrics"), 1);
    }

    #[test]
    fn feedback_and_history() {
        let c = mem();
        handle(&c, turn("a"), 7, 10).unwrap();
        handle(&c, turn("b"), 7, 20).unwrap();
        handle(
            &c,
            DbMsg::Feedback {
                id: "a".into(),
                value: -5,
            },
            7,
            30,
        )
        .unwrap();
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        handle(
            &c,
            DbMsg::History {
                limit: 10,
                reply: tx,
            },
            7,
            30,
        )
        .unwrap();
        let items = rx.try_recv().unwrap();
        assert_eq!(
            items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert_eq!(items[1].feedback, -1);
    }

    #[test]
    fn migrates_old_schema() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE turns (id TEXT PRIMARY KEY, ts INTEGER, hash INTEGER, model TEXT, read_line TEXT, ocr_text TEXT, answer TEXT, feedback INTEGER);
             CREATE TABLE metrics (req_id TEXT, stage TEXT, ms INTEGER, ts INTEGER, capture_target TEXT);",
        )
        .unwrap();
        init(&c).unwrap();
        handle(&c, turn("x"), 7, 1).unwrap();
        assert_eq!(count(&c, "turns"), 1);
    }
}
