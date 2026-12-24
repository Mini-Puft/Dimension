//! Prints every tool and every check as JSON, for the user guide (scripts/make_guide.py).

use dimension_review::RULES;
use dimension_tools::TOOLS;
use serde_json::json;

fn main() {
    let tool = |t: &dimension_tools::Tool| json!({"name": t.name, "group": t.group, "description": t.description, "example": t.example, "properties": t.properties, "required": t.required});
    let rules: Vec<_> = RULES.iter().map(|r| json!([r.0, r.1])).collect();
    println!("{}", json!({"tools": TOOLS.iter().map(tool).collect::<Vec<_>>(), "rules": rules}));
}
