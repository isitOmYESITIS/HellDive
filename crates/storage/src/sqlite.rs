//! Bundled SQLite implementation of [`TaskStore`] (`tasks.sqlite`).
//!
//! Design choices:
//! - Uses bundled SQLite (`rusqlite` with `default-features = false, features = ["bundled"]`),
//!   so clean Windows PCs do not need a separate `sqlite3.dll`.
//! - Enables WAL mode (`PRAGMA journal_mode = WAL`) on file databases for fast
//!   concurrent reads alongside writes, plus a 5-second `busy_timeout`.
//! - Uses `INTEGER PRIMARY KEY AUTOINCREMENT` so task IDs stay strictly
//!   monotonic across restarts and even after old rows are pruned.
//! - Scrubs `summary`, `target_app`, and every note through
//!   [`SharedRedactor::scrub_for_storage`] **before** every SQLite write so
//!   registered API keys and typed secrets never land in `tasks.sqlite`.
//! - Prunes only finished (`done` / `stopped`) rows when enforcing
//!   `max_tasks`, leaving `active` and `queued` tasks intact.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use helldive_privacy::SharedRedactor;
use rusqlite::{Connection, OptionalExtension, params};

use crate::task::{StorageError, TaskOrigin, TaskRecord, TaskStatus, TaskStore};

/// Current SQLite schema version recorded in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 1;

/// Default maximum number of completed/stopped rows retained in `tasks.sqlite`.
pub const DEFAULT_MAX_TASKS: usize = 1_000;

/// Persistent (or in-memory) SQLite task history store.
pub struct SqliteTaskStore {
    conn: Mutex<Connection>,
    redactor: SharedRedactor,
    max_tasks: usize,
}

impl SqliteTaskStore {
    /// Opens or creates `tasks.sqlite` at `path`, creating parent directories
    /// when missing, enabling WAL mode, and initializing the schema.
    pub fn open(path: impl AsRef<Path>, redactor: SharedRedactor) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| StorageError::new(format!("failed to create db directory: {e}")))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| StorageError::new(format!("failed to open sqlite db: {e}")))?;
        Self::init(conn, redactor, true)
    }

    /// Opens a transient in-memory SQLite store (handy for offline tests).
    pub fn open_in_memory(redactor: SharedRedactor) -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| StorageError::new(format!("failed to open in-memory sqlite db: {e}")))?;
        Self::init(conn, redactor, false)
    }

    /// Sets the maximum number of finished (`done`/`stopped`) tasks retained on
    /// insert (`0` disables automatic pruning).
    #[must_use]
    pub fn with_max_tasks(mut self, max_tasks: usize) -> Self {
        self.max_tasks = max_tasks;
        self
    }

    fn init(
        conn: Connection,
        redactor: SharedRedactor,
        enable_wal: bool,
    ) -> Result<Self, StorageError> {
        conn.pragma_update(None, "busy_timeout", 5_000i64)
            .map_err(|e| StorageError::new(format!("failed to set busy_timeout: {e}")))?;

        if enable_wal {
            // WAL allows readers (e.g. History UI) to run concurrently with writes.
            conn.pragma_update(None, "journal_mode", "WAL")
                .map_err(|e| StorageError::new(format!("failed to enable WAL mode: {e}")))?;
            conn.pragma_update(None, "synchronous", "NORMAL")
                .map_err(|e| StorageError::new(format!("failed to set synchronous=NORMAL: {e}")))?;
        }

        // Refuse to open or silently downgrade a database created by a newer schema.
        let existing_version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| StorageError::new(format!("failed to read user_version: {e}")))?;
        if !(0..=SCHEMA_VERSION).contains(&existing_version) {
            return Err(StorageError::new(format!(
                "unsupported sqlite schema version {existing_version} (expected <= {SCHEMA_VERSION})"
            )));
        }

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tasks (
                 id          INTEGER PRIMARY KEY AUTOINCREMENT,
                 origin      TEXT    NOT NULL CHECK (origin IN ('user', 'model')),
                 status      TEXT    NOT NULL CHECK (status IN ('active', 'queued', 'done', 'stopped')),
                 summary     TEXT    NOT NULL,
                 target_app  TEXT,
                 notes_json  TEXT    NOT NULL,
                 created_ms  INTEGER NOT NULL,
                 updated_ms  INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_tasks_id_desc ON tasks (id DESC);",
        )
        .map_err(|e| StorageError::new(format!("failed to initialize schema: {e}")))?;

        if existing_version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|e| StorageError::new(format!("failed to set user_version: {e}")))?;
        }

        Ok(Self {
            conn: Mutex::new(conn),
            redactor,
            max_tasks: DEFAULT_MAX_TASKS,
        })
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StorageError> {
        self.conn
            .lock()
            .map_err(|_| StorageError::new("sqlite connection lock poisoned"))
    }

    /// Returns the active SQLite journal mode (e.g. `"wal"` or `"memory"`).
    pub fn journal_mode(&self) -> Result<String, StorageError> {
        let conn = self.lock_conn()?;
        conn.pragma_query_value(None, "journal_mode", |row| row.get(0))
            .map_err(|e| StorageError::new(format!("failed to read journal_mode: {e}")))
    }

    /// Returns the total number of stored rows across all statuses.
    pub fn count(&self) -> Result<usize, StorageError> {
        let conn = self.lock_conn()?;
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0))
            .map_err(|e| StorageError::new(format!("failed to count tasks: {e}")))?;
        usize::try_from(n).map_err(|_| StorageError::new("task count overflowed usize"))
    }

    /// Deletes a single task by ID, returning `true` if a row was removed.
    pub fn delete(&mut self, id: u64) -> Result<bool, StorageError> {
        let id_i64 = to_i64(id, "task id")?;
        let conn = self.lock_conn()?;
        let rows = conn
            .execute("DELETE FROM tasks WHERE id = ?1", params![id_i64])
            .map_err(|e| StorageError::new(format!("failed to delete task: {e}")))?;
        Ok(rows > 0)
    }

    /// Prunes the oldest finished (`done` / `stopped`) rows so at most
    /// `max_tasks` finished rows remain. `active` and `queued` rows are kept.
    /// Returns the number of rows deleted.
    pub fn prune(&mut self, max_tasks: usize) -> Result<usize, StorageError> {
        let keep = to_i64(max_tasks as u64, "max_tasks")?;
        let conn = self.lock_conn()?;
        Self::prune_conn(&conn, keep)
    }

    fn prune_conn(conn: &Connection, keep_finished: i64) -> Result<usize, StorageError> {
        let deleted = conn
            .execute(
                "DELETE FROM tasks
                 WHERE id IN (
                     SELECT id FROM tasks
                     WHERE status IN ('done', 'stopped')
                     ORDER BY id DESC
                     LIMIT -1 OFFSET ?1
                 )",
                params![keep_finished],
            )
            .map_err(|e| StorageError::new(format!("failed to prune tasks: {e}")))?;
        Ok(deleted)
    }

    fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
        let id_i64: i64 = row.get(0)?;
        let origin_s: String = row.get(1)?;
        let status_s: String = row.get(2)?;
        let summary: String = row.get(3)?;
        let target_app: Option<String> = row.get(4)?;
        let notes_json: String = row.get(5)?;
        let created_i64: i64 = row.get(6)?;
        let updated_i64: i64 = row.get(7)?;

        let id = u64::try_from(id_i64).map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Integer,
                Box::new(StorageError::new("negative task id in sqlite")),
            )
        })?;
        let origin = parse_origin(&origin_s).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?;
        let status = parse_status(&status_s).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(err))
        })?;
        let notes: Vec<String> = serde_json::from_str(&notes_json).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(err))
        })?;
        let created_ms = u64::try_from(created_i64).map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                6,
                rusqlite::types::Type::Integer,
                Box::new(StorageError::new("negative created_ms in sqlite")),
            )
        })?;
        let updated_ms = u64::try_from(updated_i64).map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                7,
                rusqlite::types::Type::Integer,
                Box::new(StorageError::new("negative updated_ms in sqlite")),
            )
        })?;

        Ok(TaskRecord {
            id,
            origin,
            status,
            summary,
            target_app,
            notes,
            created_ms,
            updated_ms,
        })
    }
}

impl TaskStore for SqliteTaskStore {
    /// Inserts a new task using SQLite's `AUTOINCREMENT` ID (ignoring any
    /// placeholder `record.id`), scrubbing all text fields before writing.
    fn insert(&mut self, record: TaskRecord) -> Result<u64, StorageError> {
        let created_ms = to_i64(record.created_ms, "created_ms")?;
        let updated_ms = to_i64(record.updated_ms, "updated_ms")?;

        // Scrub secrets and typed text BEFORE anything touches SQLite.
        let clean_summary = self.redactor.scrub_for_storage(&record.summary);
        let clean_target = record
            .target_app
            .as_deref()
            .map(|app| self.redactor.scrub_for_storage(app));
        let clean_notes: Vec<String> = record
            .notes
            .iter()
            .map(|note| self.redactor.scrub_for_storage(note))
            .collect();
        let notes_json = serde_json::to_string(&clean_notes)
            .map_err(|e| StorageError::new(format!("failed to serialize notes: {e}")))?;

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO tasks (origin, status, summary, target_app, notes_json, created_ms, updated_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                origin_str(record.origin),
                status_str(record.status),
                clean_summary,
                clean_target,
                notes_json,
                created_ms,
                updated_ms,
            ],
        )
        .map_err(|e| StorageError::new(format!("failed to insert task: {e}")))?;

        let row_id = conn.last_insert_rowid();
        let assigned_id =
            u64::try_from(row_id).map_err(|_| StorageError::new("negative inserted row id"))?;

        if self.max_tasks > 0 {
            let keep = to_i64(self.max_tasks as u64, "max_tasks")?;
            let _ = Self::prune_conn(&conn, keep)?;
        }

        Ok(assigned_id)
    }

    fn set_status(
        &mut self,
        id: u64,
        status: TaskStatus,
        updated_ms: u64,
    ) -> Result<(), StorageError> {
        let id_i64 = to_i64(id, "task id")?;
        let updated_i64 = to_i64(updated_ms, "updated_ms")?;
        let conn = self.lock_conn()?;
        let changed = conn
            .execute(
                "UPDATE tasks SET status = ?1, updated_ms = ?2 WHERE id = ?3",
                params![status_str(status), updated_i64, id_i64],
            )
            .map_err(|e| StorageError::new(format!("failed to update task status: {e}")))?;
        if changed == 0 {
            return Err(StorageError::new(format!("task {id} not found")));
        }
        if matches!(status, TaskStatus::Done | TaskStatus::Stopped) && self.max_tasks > 0 {
            let keep = to_i64(self.max_tasks as u64, "max_tasks")?;
            let _ = Self::prune_conn(&conn, keep)?;
        }
        Ok(())
    }

    fn get(&self, id: u64) -> Result<Option<TaskRecord>, StorageError> {
        let id_i64 = to_i64(id, "task id")?;
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT id, origin, status, summary, target_app, notes_json, created_ms, updated_ms
             FROM tasks WHERE id = ?1",
            params![id_i64],
            Self::map_row,
        )
        .optional()
        .map_err(|e| StorageError::new(format!("failed to query task {id}: {e}")))
    }

    fn list_recent(&self, limit: usize) -> Result<Vec<TaskRecord>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = to_i64(limit as u64, "limit")?;
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, origin, status, summary, target_app, notes_json, created_ms, updated_ms
                 FROM tasks ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| StorageError::new(format!("failed to prepare list_recent: {e}")))?;
        let rows = stmt
            .query_map(params![limit_i64], Self::map_row)
            .map_err(|e| StorageError::new(format!("failed to query recent tasks: {e}")))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| StorageError::new(format!("failed to decode task: {e}")))?);
        }
        Ok(out)
    }
}

fn to_i64(val: u64, field: &str) -> Result<i64, StorageError> {
    i64::try_from(val).map_err(|_| StorageError::new(format!("{field} exceeds SQLite i64 range")))
}

const fn origin_str(origin: TaskOrigin) -> &'static str {
    match origin {
        TaskOrigin::User => "user",
        TaskOrigin::Model => "model",
    }
}

fn parse_origin(s: &str) -> Result<TaskOrigin, StorageError> {
    match s {
        "user" => Ok(TaskOrigin::User),
        "model" => Ok(TaskOrigin::Model),
        other => Err(StorageError::new(format!("unknown task origin: {other}"))),
    }
}

const fn status_str(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Active => "active",
        TaskStatus::Queued => "queued",
        TaskStatus::Done => "done",
        TaskStatus::Stopped => "stopped",
    }
}

fn parse_status(s: &str) -> Result<TaskStatus, StorageError> {
    match s {
        "active" => Ok(TaskStatus::Active),
        "queued" => Ok(TaskStatus::Queued),
        "done" => Ok(TaskStatus::Done),
        "stopped" => Ok(TaskStatus::Stopped),
        other => Err(StorageError::new(format!("unknown task status: {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helldive_privacy::{PrivacyRedactor, TypedTextKind};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_db_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("helldive-sqlite-{label}-{nanos}/tasks.sqlite"))
    }

    fn cleanup_db(path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    fn sample_record(status: TaskStatus, summary: &str) -> TaskRecord {
        TaskRecord {
            id: 0,
            origin: TaskOrigin::User,
            status,
            summary: summary.to_owned(),
            target_app: Some("notepad.exe".to_owned()),
            notes: vec!["step 1".to_owned()],
            created_ms: 1_000,
            updated_ms: 1_000,
        }
    }

    #[test]
    fn crud_and_list_recent_order() {
        let mut store =
            SqliteTaskStore::open_in_memory(SharedRedactor::new(PrivacyRedactor::new())).unwrap();

        let id1 = store
            .insert(sample_record(TaskStatus::Active, "open notepad"))
            .unwrap();
        let id2 = store
            .insert(sample_record(TaskStatus::Queued, "scroll down"))
            .unwrap();
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);

        store.set_status(id1, TaskStatus::Done, 2_500).unwrap();
        let fetched = store.get(id1).unwrap().unwrap();
        assert_eq!(fetched.status, TaskStatus::Done);
        assert_eq!(fetched.updated_ms, 2_500);

        let recent = store.list_recent(10).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].id, 2);
        assert_eq!(recent[1].id, 1);

        assert!(store.list_recent(0).unwrap().is_empty());
        assert!(store.get(999).unwrap().is_none());
        assert!(store.set_status(999, TaskStatus::Stopped, 3_000).is_err());
    }

    #[test]
    fn wal_mode_persistence_and_monotonic_ids_across_reopen() {
        let path = temp_db_path("persist");
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        let (id1, id2) = {
            let mut store = SqliteTaskStore::open(&path, redactor.clone()).unwrap();
            assert_eq!(store.journal_mode().unwrap().to_ascii_lowercase(), "wal");
            let a = store
                .insert(sample_record(TaskStatus::Done, "first"))
                .unwrap();
            let b = store
                .insert(sample_record(TaskStatus::Stopped, "second"))
                .unwrap();
            // Delete the highest row to verify AUTOINCREMENT never reuses ID 2.
            assert!(store.delete(b).unwrap());
            (a, b)
        };

        let mut reopened = SqliteTaskStore::open(&path, redactor).unwrap();
        assert_eq!(reopened.get(id1).unwrap().unwrap().summary, "first");
        assert!(reopened.get(id2).unwrap().is_none());
        let id3 = reopened
            .insert(sample_record(TaskStatus::Done, "third"))
            .unwrap();
        assert!(
            id3 > id2,
            "expected strictly monotonic id > {id2}, got {id3}"
        );

        drop(reopened);
        cleanup_db(&path);
    }

    #[test]
    fn prune_keeps_active_and_queued_and_drops_oldest_finished() {
        let mut store =
            SqliteTaskStore::open_in_memory(SharedRedactor::new(PrivacyRedactor::new()))
                .unwrap()
                .with_max_tasks(2);

        let active_id = store
            .insert(sample_record(TaskStatus::Active, "running"))
            .unwrap();
        let queued_id = store
            .insert(sample_record(TaskStatus::Queued, "waiting"))
            .unwrap();
        let done1 = store
            .insert(sample_record(TaskStatus::Done, "old done"))
            .unwrap();
        let done2 = store
            .insert(sample_record(TaskStatus::Stopped, "mid stopped"))
            .unwrap();
        let done3 = store
            .insert(sample_record(TaskStatus::Done, "new done"))
            .unwrap();

        assert_eq!(store.count().unwrap(), 4);
        assert!(store.get(active_id).unwrap().is_some());
        assert!(store.get(queued_id).unwrap().is_some());
        assert!(store.get(done1).unwrap().is_none());
        assert!(store.get(done2).unwrap().is_some());
        assert!(store.get(done3).unwrap().is_some());
    }

    #[test]
    fn scrubs_secrets_and_typed_text_before_writing_to_disk() {
        let path = temp_db_path("redact");
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let api_key = "sk-test-secret-key-9988776655";
        let password = "my-canary-password-42";
        redactor.remember_secret(api_key);
        redactor.record_typed_with_kind(password, TypedTextKind::Password);

        let mut store = SqliteTaskStore::open(&path, redactor).unwrap();
        let id = store
            .insert(TaskRecord {
                id: 0,
                origin: TaskOrigin::User,
                status: TaskStatus::Done,
                summary: format!("login failed with {api_key}"),
                target_app: Some(format!("app-{api_key}.exe")),
                notes: vec![format!("typed {password}")],
                created_ms: 10,
                updated_ms: 20,
            })
            .unwrap();

        let saved = store.get(id).unwrap().unwrap();
        assert!(!saved.summary.contains(api_key));
        assert!(!saved.target_app.as_deref().unwrap_or("").contains(api_key));
        assert!(!saved.notes[0].contains(password));
        drop(store);

        for file_path in [path.clone(), path.with_file_name("tasks.sqlite-wal")] {
            if !file_path.exists() {
                continue;
            }
            let raw_bytes = fs::read(&file_path).unwrap();
            let raw_lossy = String::from_utf8_lossy(&raw_bytes);
            assert!(
                !raw_lossy.contains(api_key),
                "API key leaked in {}",
                file_path.display()
            );
            assert!(
                !raw_lossy.contains(password),
                "password leaked in {}",
                file_path.display()
            );
        }

        cleanup_db(&path);
    }

    #[test]
    fn set_status_prunes_finished_and_rejects_future_schema_version() {
        let mut store =
            SqliteTaskStore::open_in_memory(SharedRedactor::new(PrivacyRedactor::new()))
                .unwrap()
                .with_max_tasks(2);

        let id1 = store
            .insert(sample_record(TaskStatus::Active, "one"))
            .unwrap();
        let id2 = store
            .insert(sample_record(TaskStatus::Active, "two"))
            .unwrap();
        let id3 = store
            .insert(sample_record(TaskStatus::Active, "three"))
            .unwrap();
        assert_eq!(store.count().unwrap(), 3);

        store.set_status(id1, TaskStatus::Done, 10).unwrap();
        store.set_status(id2, TaskStatus::Stopped, 20).unwrap();
        store.set_status(id3, TaskStatus::Done, 30).unwrap();

        assert_eq!(store.count().unwrap(), 2);
        assert!(store.get(id1).unwrap().is_none());
        assert!(store.get(id2).unwrap().is_some());
        assert!(store.get(id3).unwrap().is_some());

        let path = temp_db_path("future-version");
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        {
            let _ = SqliteTaskStore::open(&path, redactor.clone()).unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        assert!(SqliteTaskStore::open(&path, redactor).is_err());
        {
            let conn = Connection::open(&path).unwrap();
            let ver: i64 = conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(ver, SCHEMA_VERSION + 1);
        }
        cleanup_db(&path);
    }

    #[test]
    fn sqlite_store_is_send_sync_task_store() {
        fn assert_traits<T: TaskStore + Send + Sync>() {}
        assert_traits::<SqliteTaskStore>();
    }
}
