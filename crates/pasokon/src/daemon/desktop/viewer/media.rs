//! Opening one media session, its WebSocket, key requests and closing it.

use std::time::Duration;

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use futures_util::StreamExt;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use super::super::connection::Connection;
use super::super::errors;
use super::gate::PacketInfo;
use super::packet;
use super::profile::Profile;
use super::record::{self, EndWhy};
use super::run::{Active, KEY_WAIT, Runner};

const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const TICKET_TTL_SECONDS: u64 = 30;
const CLOSE_LIMIT: Duration = Duration::from_secs(2);

pub(crate) type Socket = cua_spacesd_client::RoutedWebSocket;

struct CloseGuard {
    connection: Connection,
    session_id: Option<String>,
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        let Some(session_id) = self.session_id.take() else {
            return;
        };
        let connection = self.connection.clone();
        tokio::spawn(async move {
            let _ = tokio::time::timeout(CLOSE_LIMIT, async {
                let _ = connection
                    .client()
                    .stream()
                    .close_media(pb::CloseMediaRequest {
                        media_session_id: session_id,
                    })
                    .await;
            })
            .await;
        });
    }
}

/// One open media session and its attached socket.
pub(crate) struct Media {
    guard: CloseGuard,
    pub(crate) socket: Socket,
}

impl Media {
    pub(crate) async fn open(
        connection: Connection,
        profile: Profile,
        max_dimension: u32,
        bitrate_kbps: u32,
    ) -> Result<Self, CoreError> {
        let request = pb::OpenMediaRequest {
            target: Some(pb::MediaTarget {
                target: Some(pb::media_target::Target::DisplayId("primary".into())),
            }),
            codecs: vec![pb::MediaCodec::H264 as i32],
            max_fps: profile.max_fps(),
            max_dimension,
            bitrate_kbps,
            policy: pb::SessionPolicy::ViewOnly as i32,
            ticket_ttl: Some(Duration::from_secs(TICKET_TTL_SECONDS).into()),
            ..Default::default()
        };
        let limit = connection.timeouts().request;
        let mut client = connection.client().stream();
        let response = connection
            .request(limit, || client.open_media(request))
            .await?
            .into_inner();
        let guard = CloseGuard {
            connection: connection.clone(),
            session_id: Some(response.media_session_id.clone()),
        };
        let url = connection.client().endpoint().ws_url(&response.ws_path);
        let mut config = WebSocketConfig::default();
        config.max_message_size = Some(MAX_MESSAGE_BYTES);
        let request = match url.as_str().into_client_request() {
            Ok(request) => request,
            Err(_) => return Err(errors::desktop_failed()),
        };
        let (socket, _) =
            match cua_spacesd_client::connect_websocket(request, Some(config), limit).await {
                Ok(pair) => pair,
                Err(_) => return Err(errors::desktop_failed()),
            };
        Ok(Self { guard, socket })
    }

    pub(crate) async fn request_keyframe(&mut self) -> Result<(), CoreError> {
        let Some(session_id) = self.guard.session_id.clone() else {
            return Err(errors::desktop_failed());
        };
        let connection = &self.guard.connection;
        let limit = connection.timeouts().request;
        let mut client = connection.client().stream();
        connection
            .request(limit, || {
                let request = pb::RequestKeyframeRequest {
                    media_session_id: session_id.clone(),
                };
                client.request_keyframe(request)
            })
            .await
            .map(|_| ())
    }
}

impl Runner {
    pub(super) async fn request_key(&mut self) -> Option<EndWhy> {
        if self.key_wait.is_some() || !matches!(self.active, Some(Active::Video(_))) {
            return None;
        }
        self.ensure_key_request().await
    }

    pub(super) async fn ensure_key_request(&mut self) -> Option<EndWhy> {
        if self.key_wait.is_some() {
            return None;
        }
        let Some(Active::Video(media)) = &mut self.active else {
            return None;
        };
        self.key_wait = Some(Instant::now() + KEY_WAIT);
        if media.request_keyframe().await.is_err() {
            return self.fail_source().await;
        }
        None
    }

    pub(super) async fn video(
        &mut self,
        message: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    ) -> Option<EndWhy> {
        match message {
            Some(Ok(Message::Binary(bytes))) => {
                let packet = packet::parse(&bytes)?;
                let info = PacketInfo {
                    codec_epoch: packet.codec_epoch,
                    width: packet.width,
                    height: packet.height,
                    key: packet.key,
                    size: packet.payload.len(),
                };
                let outcome = self.gate.on_packet(&info);
                if outcome.step_down {
                    return self.reopen().await;
                }
                if outcome.send {
                    let frame = record::frame(
                        outcome.epoch,
                        "h264",
                        packet.key,
                        packet.width,
                        packet.height,
                        packet.timestamp_us,
                        &packet.payload,
                    );
                    if self.frames.try_send(frame).is_ok() {
                        if packet.key {
                            self.key_wait = None;
                        }
                    } else {
                        self.gate.on_channel_full();
                        return self.ensure_key_request().await;
                    }
                } else if outcome.request_key {
                    return self.ensure_key_request().await;
                }
                None
            }
            Some(Ok(Message::Text(text))) => {
                if packet::is_error_text(text.as_str()) {
                    self.fail_source().await
                } else {
                    None
                }
            }
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => self.fail_source().await,
            Some(Ok(_)) => None,
        }
    }
}

pub(super) async fn next_video(
    active: &mut Option<Active>,
) -> Option<Result<Message, tokio_tungstenite::tungstenite::Error>> {
    match active {
        Some(Active::Video(media)) => media.socket.next().await,
        _ => std::future::pending().await,
    }
}
