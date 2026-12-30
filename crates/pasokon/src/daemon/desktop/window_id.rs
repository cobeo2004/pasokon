//! Making and parsing window ids as `<epoch>:<id>`.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;

use super::errors;

pub(crate) fn make(reference: &pb::WindowRef) -> String {
    format!("{}:{}", reference.epoch, reference.id)
}

pub(crate) fn parse(text: &str) -> Result<pb::WindowRef, CoreError> {
    let (epoch_text, id) = text.split_once(':').ok_or_else(errors::invalid_input)?;
    let epoch = epoch_text
        .parse::<u64>()
        .map_err(|_| errors::invalid_input())?;
    if id.is_empty() {
        return Err(errors::invalid_input());
    }
    Ok(pb::WindowRef {
        id: id.to_string(),
        epoch,
    })
}
