pub enum GoalType {
    WordCount,
}
// this should really be a trait but for now just do it like a word count
pub struct Goal {
    type_: GoalType,
    target_date: Option<String>,   // time
    word_count: Option<usize>, // should goal be an IMPL? Or is a goal always a word count?
}

pub enum Status {
    Planning,
    Drafting,
    Revising,
    Complete,
}

pub struct WordCount {
    pub date: String,
    pub count: usize,
}
