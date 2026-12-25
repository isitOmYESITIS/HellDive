//! Task history records and the `TaskStore` trait seam.
//!
//! Keeping this trait here lets `helldive-brain` record and query tasks today
//! while the bundled SQLite (`rusqlite`) implementation lands separately.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Who initiated a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskOrigin {
    /// Started directly by the human user.
    User,
    /// Initiated or queued by a model/MCP client.
    Model,
}

/// Lifecycle state of a stored task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Active,
    Queued,
    Done,
    Stopped,
}

/// One stored task history entry.
///
/// `summary` and `notes` must already have typed text scrubbed before storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskRecord {
    pub id: u64,
    pub origin: TaskOrigin,
    pub status: TaskStatus,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_app: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub created_ms: u64,
    pub updated_ms: u64,
}

/// Error returned by a [`TaskStore`] implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageError {
    pub message: String,
}

impl StorageError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StorageError {}

/// Persistent or in-memory task history backend.
pub trait TaskStore: Send + Sync {
    /// Inserts a new task and returns its monotonic ID.
    fn insert(&mut self, record: TaskRecord) -> Result<u64, StorageError>;

    /// Updates a task's status and `updated_ms` timestamp.
    fn set_status(
        &mut self,
        id: u64,
        status: TaskStatus,
        updated_ms: u64,
    ) -> Result<(), StorageError>;

    /// Returns a task by ID if present.
    fn get(&self, id: u64) -> Result<Option<TaskRecord>, StorageError>;

    /// Returns up to `limit` most recent tasks, newest first.
    fn list_recent(&self, limit: usize) -> Result<Vec<TaskRecord>, StorageError>;
}
