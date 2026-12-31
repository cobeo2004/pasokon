//! Reading an OpenMedia gRPC-Web answer: its media session id and socket ticket.

use cua_spacesd_client::pb;
use prost::Message as _;

/// What one OpenMedia answer opened.
pub(crate) struct MediaNote {
    pub(crate) media_session_id: String,
    pub(crate) ticket: String,
}

/// A valid gRPC-Web answer, with the first data frame's OpenMedia note if any.
pub(crate) enum OpenMediaRead {
    Note(MediaNote),
    NoData,
}

/// Reads the first data frame of a gRPC-Web answer as an OpenMediaResponse.
pub(crate) fn read_open_media(body: &[u8]) -> Result<OpenMediaRead, ()> {
    let mut rest = body;
    let mut first = None;
    while !rest.is_empty() {
        if rest.len() < 5 {
            return Err(());
        }
        let flags = rest[0];
        let len = u32::from_be_bytes([rest[1], rest[2], rest[3], rest[4]]) as usize;
        let end = 5usize.checked_add(len).ok_or(())?;
        if rest.len() < end {
            return Err(());
        }
        let payload = &rest[5..end];
        if first.is_none() && flags & 0x80 == 0 {
            if flags & 0x01 != 0 {
                return Err(());
            }
            first = Some(payload);
        }
        rest = &rest[end..];
    }
    let Some(payload) = first else {
        return Ok(OpenMediaRead::NoData);
    };
    let response = pb::OpenMediaResponse::decode(payload).map_err(|_| ())?;
    if response.media_session_id.is_empty() {
        return Err(());
    }
    let ticket = ticket_from_ws_path(&response.ws_path).ok_or(())?;
    Ok(OpenMediaRead::Note(MediaNote {
        media_session_id: response.media_session_id,
        ticket,
    }))
}

fn ticket_from_ws_path(ws_path: &str) -> Option<String> {
    let (_, query) = ws_path.split_once('?')?;
    let mut ticket = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        if key == "ticket" {
            if ticket.is_some() || value.is_empty() {
                return None;
            }
            ticket = Some(value.to_string());
        }
    }
    ticket
}

/// Reads the media_session_id a CloseMedia, SetPreferences or RequestKeyframe asks for.
pub(crate) fn request_media_id(path: &str, body: &[u8]) -> Option<String> {
    let payload = first_frame(body)?;
    let id = if path.ends_with("/CloseMedia") {
        pb::CloseMediaRequest::decode(payload)
            .ok()?
            .media_session_id
    } else if path.ends_with("/SetPreferences") {
        pb::SetPreferencesRequest::decode(payload)
            .ok()?
            .media_session_id
    } else {
        pb::RequestKeyframeRequest::decode(payload)
            .ok()?
            .media_session_id
    };
    Some(id)
}

fn first_frame(body: &[u8]) -> Option<&[u8]> {
    if body.len() < 5 || body[0] & 0x81 != 0 {
        return None;
    }
    let len = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
    let end = 5usize.checked_add(len)?;
    if body.len() < end {
        return None;
    }
    Some(&body[5..end])
}
