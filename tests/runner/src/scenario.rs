use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Scenario {
    pub name: String,
}

pub fn run_cases(
    filter: Option<String>,
    root: &str,
    sodigy_path: &str,
) -> Vec<Scenario> {
    todo!()
}

