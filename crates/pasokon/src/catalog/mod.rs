//! The tool catalog: tool metadata, schema cleaning, signatures and search.

mod name;
mod rank;
mod schema;
mod search;
mod signature;
mod tool;

pub use name::camel_case;
pub(crate) use search::script_tools;
#[cfg(feature = "testing")]
pub use search::table;
pub use search::{Answer, CategoryAnswer, ToolAnswer, describe, list, search};
pub use tool::{Category, ToolInfo};
