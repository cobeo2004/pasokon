//! Errors issued by the Rust side, kept by number for JS error objects.

use std::collections::HashMap;

use serde_json::json;

#[derive(Clone)]
pub struct Issued {
    pub id: u64,
    pub code: String,
    pub message: String,
    pub tool: Option<String>,
}

impl Issued {
    pub fn marker(&self) -> String {
        json!({
            "id": self.id,
            "code": self.code,
            "message": self.message,
            "tool": self.tool,
        })
        .to_string()
    }
}

pub struct ErrorTable {
    next: u64,
    entries: HashMap<u64, Issued>,
}

impl ErrorTable {
    pub fn new() -> Self {
        Self {
            next: 1,
            entries: HashMap::new(),
        }
    }

    pub fn issue(
        &mut self,
        code: impl Into<String>,
        message: impl Into<String>,
        tool: Option<&str>,
    ) -> Issued {
        let id = self.next;
        self.next = self.next.saturating_add(1);
        let issued = Issued {
            id,
            code: code.into(),
            message: message.into(),
            tool: tool.map(str::to_string),
        };
        self.entries.insert(id, issued.clone());
        issued
    }

    pub fn issued(&self, id: u64) -> Option<Issued> {
        self.entries.get(&id).cloned()
    }
}
