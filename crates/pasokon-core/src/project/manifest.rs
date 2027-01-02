//! Parsing `.pasokon.json` without touching the file system.

use std::fmt;

use serde_json::Value;

pub(crate) use super::ready_url::parse_ready_url;
use super::ready_url::{READY_URL_ERROR, ReadyUrl};

/// The largest `.pasokon.json` file we read.
pub const MAX_MANIFEST_BYTES: u64 = 65_536;

const MAX_SETUP_COMMANDS: usize = 10;
const MAX_COMMAND_CHARS: usize = 4_096;
const MAX_PREVIEW_PORT_MIN: u16 = 1_024;
const MAX_PREVIEW_PORT_MAX: u16 = 49_151;
const MAX_CREDENTIALS: usize = 20;
const MAX_CREDENTIAL_CHARS: usize = 64;
const MAX_ERRORS: usize = 5;
const MAX_UNKNOWN_FIELD_CHARS: usize = 40;

const COMMAND_ERROR: &str = " must be a command of 1 to 4096 characters.";
const SETUP_ERROR: &str = "setup must be a command or a list of 1 to 10 commands.";
const CREDENTIALS_ERROR: &str = "credentials must be a list of up to 20 different names.";
const PORT_ERROR: &str = "previewPort must be a whole number from 1024 to 49151.";

/// The commands, address and settings of one project's `.pasokon.json`.
#[derive(Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The setup commands, in order.
    pub setup: Vec<String>,
    /// The command that starts the project's server.
    pub start: Option<String>,
    /// The address the server answers on.
    pub ready_url: Option<ReadyUrl>,
    /// The port the Mac may open for a preview.
    pub preview_port: Option<u16>,
    /// The names of the credentials the project needs.
    pub credentials: Vec<String>,
}

impl fmt::Debug for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Manifest")
            .field("setup", &format_args!("[private; {}]", self.setup.len()))
            .field("start", &self.start.as_ref().map(|_| "[private]"))
            .field("ready_url", &self.ready_url)
            .field("preview_port", &self.preview_port)
            .field(
                "credentials",
                &format_args!("[private; {}]", self.credentials.len()),
            )
            .finish()
    }
}

/// Parses `.pasokon.json` bytes and reports up to five plain sentences.
pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, Vec<String>> {
    let value: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            return Err(vec![format!(
                "The file is not valid JSON (line {}, column {}).",
                error.line(),
                error.column()
            )]);
        }
    };
    let Value::Object(map) = value else {
        return Err(vec!["The file must hold one JSON object.".to_string()]);
    };
    let mut errors = Vec::new();
    if let Some(schema) = map.get("$schema")
        && !schema.is_string()
    {
        push(&mut errors, "$schema must be text.".to_string());
    }

    let mut setup = Vec::new();
    match map.get("setup") {
        None => {}
        Some(Value::String(_)) => {
            validate_command(map.get("setup"), "setup", &mut setup, &mut errors)
        }
        Some(Value::Array(items)) if (1..=MAX_SETUP_COMMANDS).contains(&items.len()) => {
            for (index, item) in items.iter().enumerate() {
                let field = format!("setup[{index}]");
                validate_command(Some(item), &field, &mut setup, &mut errors);
            }
        }
        Some(_) => push(&mut errors, SETUP_ERROR.to_string()),
    }

    let mut start = None;
    if map.contains_key("start") {
        let mut commands = Vec::new();
        validate_command(map.get("start"), "start", &mut commands, &mut errors);
        start = commands.into_iter().next();
    }

    let mut ready_url = None;
    if let Some(value) = map.get("readyUrl") {
        let parsed = value.as_str().and_then(parse_ready_url);
        match parsed {
            Some(url) => ready_url = Some(url),
            None => push(&mut errors, READY_URL_ERROR.to_string()),
        }
        if start.is_none() {
            push(&mut errors, "readyUrl needs start.".to_string());
        }
    }

    let mut preview_port = None;
    if let Some(value) = map.get("previewPort") {
        match value.as_u64() {
            Some(port)
                if (u64::from(MAX_PREVIEW_PORT_MIN)..=u64::from(MAX_PREVIEW_PORT_MAX))
                    .contains(&port) =>
            {
                preview_port = Some(port as u16);
            }
            _ => push(&mut errors, PORT_ERROR.to_string()),
        }
    }

    let mut credentials = Vec::new();
    if let Some(value) = map.get("credentials") {
        match parse_credentials(value) {
            Some(names) => credentials = names,
            None => push(&mut errors, CREDENTIALS_ERROR.to_string()),
        }
    }

    for name in map.keys() {
        if !matches!(
            name.as_str(),
            "$schema" | "setup" | "start" | "readyUrl" | "previewPort" | "credentials"
        ) {
            let cleaned: String = name
                .chars()
                .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
                .take(MAX_UNKNOWN_FIELD_CHARS)
                .collect();
            push(&mut errors, format!("{cleaned} is not a known field."));
        }
    }

    if errors.is_empty() {
        Ok(Manifest {
            setup,
            start,
            ready_url,
            preview_port,
            credentials,
        })
    } else {
        Err(errors)
    }
}

fn push(errors: &mut Vec<String>, sentence: String) {
    if errors.len() < MAX_ERRORS {
        errors.push(sentence);
    }
}

fn validate_command(
    value: Option<&Value>,
    field: &str,
    out: &mut Vec<String>,
    errors: &mut Vec<String>,
) {
    if let Some(text) = value.and_then(Value::as_str) {
        let count = text.chars().count();
        let ok = (1..=MAX_COMMAND_CHARS).contains(&count)
            && !text.chars().all(char::is_whitespace)
            && !text.contains('\0');
        if ok {
            out.push(text.to_string());
            return;
        }
    }
    push(errors, format!("{field}{COMMAND_ERROR}"));
}

fn parse_credentials(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > MAX_CREDENTIALS {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    for item in items {
        let name = item.as_str()?;
        if !credential_ok(name) || names.iter().any(|seen| seen == name) {
            return None;
        }
        names.push(name.to_string());
    }
    Some(names)
}

fn credential_ok(name: &str) -> bool {
    let count = name.chars().count();
    if !(1..=MAX_CREDENTIAL_CHARS).contains(&count) {
        return false;
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
}
