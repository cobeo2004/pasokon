//! The tool catalog: tool metadata, schema cleaning, signatures and search.

mod rank;
mod schema;
mod search;
mod signature;
mod tool;

#[cfg(feature = "testing")]
pub use search::table;
pub use search::{Answer, CategoryAnswer, ToolAnswer, describe, list, search};
pub use tool::{Category, ToolInfo};
