use serde::{Deserialize, Serialize};
use time::Date;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GoalType {
    WordCount,
    StatusByDate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Status {
    Planning,
    Drafting,
    Revising,
    Complete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordCount {
    pub date: Date,
    pub count: u32,
    pub document_id: Option<usize>,
}

// this should really be a trait but for now just do it like a word count
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Goal {
    pub goal_type: GoalType,
    pub document_id: Option<usize>,
    pub target_date: Option<Date>, // time
    pub word_count: Option<u32>,
    pub status: Option<Status>,
}
