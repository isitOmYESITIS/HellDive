//! Runnable offline walkthrough of `SqliteTaskStore`.
//!
//! Run with:
//! `cargo run --locked -p helldive-storage --example dry_text`

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use helldive_privacy::{PrivacyRedactor, SharedRedactor, TypedTextKind};
use helldive_storage::SqliteTaskStore;
use helldive_storage::task::{TaskOrigin, TaskRecord, TaskStatus, TaskStore};

fn main() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after epoch")
        .as_nanos();
    let db_dir = std::env::temp_dir().join(format!("helldive-dry-text-{nanos}"));
    let db_path = db_dir.join("tasks.sqlite");

    // 1. Register fake canary secrets with P3's privacy redactor.
    let redactor = SharedRedactor::new(PrivacyRedactor::new());
    let api_key = "sk-demo-secret-key-1234567890";
    let password = "demo-password-canary-99";
    redactor.remember_secret(api_key);
    redactor.record_typed_with_kind(password, TypedTextKind::Password);

    // 2. Open SQLite DB with WAL mode and a small prune limit to watch it trim.
    let mut store = SqliteTaskStore::open(&db_path, redactor)
        .expect("open sqlite db")
        .with_max_tasks(2);
    println!("=== Opened tasks.sqlite ===");
    println!("path:         {}", db_path.display());
    println!(
        "journal_mode: {}",
        store.journal_mode().expect("read journal mode")
    );

    // 3. Redaction check: print BEFORE vs AFTER saving into SQLite.
    let raw_summary = format!("login failed using {api_key}");
    let raw_target = format!("app-{api_key}.exe");
    let raw_note = format!("typed {password}");

    println!("\n=== 1. Redaction Before Write ===");
    println!("Before insert (raw canary values intentionally omitted from output):");
    println!(
        "  summary:    [{} chars, contains_api_key={}]",
        raw_summary.len(),
        raw_summary.contains(api_key)
    );
    println!(
        "  target_app: [{} chars, contains_api_key={}]",
        raw_target.len(),
        raw_target.contains(api_key)
    );
    println!(
        "  notes[0]:   [{} chars, contains_password={}]",
        raw_note.len(),
        raw_note.contains(password)
    );

    let id1 = store
        .insert(TaskRecord {
            id: 0,
            origin: TaskOrigin::User,
            status: TaskStatus::Done,
            summary: raw_summary,
            target_app: Some(raw_target),
            notes: vec![raw_note],
            created_ms: 1_000,
            updated_ms: 1_000,
        })
        .expect("insert task 1");

    let saved = store.get(id1).expect("get task 1").expect("task 1 exists");
    println!("After reading back from SQLite (id={id1}):");
    println!("  summary:    {}", saved.summary);
    println!(
        "  target_app: {}",
        saved.target_app.as_deref().unwrap_or("<none>")
    );
    println!("  notes[0]:   {}", saved.notes[0]);

    // 4. Pruning check: max_tasks = 2 keeps active/queued + 2 newest finished.
    println!("\n=== 2. Pruning & Status Updates (max_tasks = 2 finished) ===");
    let active_id = store
        .insert(TaskRecord {
            id: 0,
            origin: TaskOrigin::User,
            status: TaskStatus::Active,
            summary: "still running task".to_owned(),
            target_app: Some("notepad.exe".to_owned()),
            notes: Vec::new(),
            created_ms: 2_000,
            updated_ms: 2_000,
        })
        .expect("insert active");
    let queued_id = store
        .insert(TaskRecord {
            id: 0,
            origin: TaskOrigin::Model,
            status: TaskStatus::Queued,
            summary: "waiting in queue".to_owned(),
            target_app: None,
            notes: Vec::new(),
            created_ms: 3_000,
            updated_ms: 3_000,
        })
        .expect("insert queued");
    let _done2 = store
        .insert(TaskRecord {
            id: 0,
            origin: TaskOrigin::User,
            status: TaskStatus::Done,
            summary: "second finished task".to_owned(),
            target_app: Some("chrome.exe".to_owned()),
            notes: Vec::new(),
            created_ms: 4_000,
            updated_ms: 4_000,
        })
        .expect("insert done 2");
    let stopped3 = store
        .insert(TaskRecord {
            id: 0,
            origin: TaskOrigin::User,
            status: TaskStatus::Stopped,
            summary: "third finished task (stopped by Escx2)".to_owned(),
            target_app: Some("cmd.exe".to_owned()),
            notes: Vec::new(),
            created_ms: 5_000,
            updated_ms: 5_000,
        })
        .expect("insert stopped 3");

    store
        .set_status(active_id, TaskStatus::Active, 5_500)
        .expect("update timestamp");

    println!(
        "Inserted 5 tasks total (active={active_id}, queued={queued_id}, stopped={stopped3})."
    );
    println!("Rows remaining in SQLite (newest first, oldest done #1 should be gone):");
    for row in store.list_recent(10).expect("list recent") {
        println!(
            "  #{id}  status={status:?}  origin={origin:?}  updated_ms={upd}  summary={sum}",
            id = row.id,
            status = row.status,
            origin = row.origin,
            upd = row.updated_ms,
            sum = row.summary
        );
    }

    // 5. Raw disk check across tasks.sqlite and any sibling -wal file.
    drop(store);
    println!("\n=== 3. Raw File Scan ===");
    for file_path in [db_path.clone(), db_dir.join("tasks.sqlite-wal")] {
        if !file_path.exists() {
            continue;
        }
        let bytes = fs::read(&file_path).expect("read sqlite file");
        let text = String::from_utf8_lossy(&bytes);
        let key_found = text.contains(api_key);
        let pw_found = text.contains(password);
        println!(
            "  {} ({} bytes) -> api_key_leaked={key_found}, password_leaked={pw_found}",
            file_path
                .file_name()
                .map_or_else(|| "?".to_owned(), |n| n.to_string_lossy().into_owned()),
            bytes.len()
        );
    }

    let _ = fs::remove_dir_all(&db_dir);
    println!("\nCleaned up temp DB directory.");
}
