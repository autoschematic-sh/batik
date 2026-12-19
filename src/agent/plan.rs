use std::path::PathBuf;

use autoschematic_core::connector::PlanResponseElement;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Applying,
    Applied,
    Denied,
    Expired,
    Stale,
    Failed,
    Blocked,
    NoChanges,
}

#[derive(Deserialize, Serialize)]
pub struct Review {
    pub id: u64,
    pub status: Status,
    pub rows: Vec<Row>,
    pub message: String,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Row {
    pub path: PathBuf,
    pub prefix: String,
    pub connector: String,
    pub address: Option<PathBuf>,
    pub change: String,
    pub issue: Option<String>,
    #[serde(default)]
    pub diff: String,
    pub operations: Vec<PlanResponseElement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Outcome {
    Applied { completed: usize },
    Stopped { completed: usize },
    Skipped,
}
