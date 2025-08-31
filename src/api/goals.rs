pub enum GoalType {
    WordCount,
}
// this should really be a trait but for now just do it like a word count
pub struct Goal {
    type_: GoalType,
    target_date: Option<String>, // time
    word_count: usize,
}

pub enum Status {
    Planning,
    Drafting,
    Revising,
    Complete,
}

