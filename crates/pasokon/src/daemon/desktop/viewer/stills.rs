//! JPEG stills through ComputerService.Screenshot, stepping quality then size.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use tokio::time::Instant;

use super::super::connection::Connection;
use super::gate::{MAX_FRAME_BYTES, dimension_below};
use super::record::{self, EndWhy};
use super::run::{Active, Runner};

const QUALITIES: [u32; 3] = [70, 50, 35];
const STILL_HOLD: std::time::Duration = std::time::Duration::from_secs(2);

/// One JPEG frame ready to send.
pub(crate) struct StillFrame {
    pub(crate) image: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Captures one still, stepping quality and then dimension until it fits.
pub(crate) async fn capture(
    connection: &Connection,
    max_dimension: &mut u32,
) -> Result<Option<StillFrame>, CoreError> {
    loop {
        for quality in QUALITIES {
            let frame = shot(connection, *max_dimension, quality).await?;
            if frame.image.len() <= MAX_FRAME_BYTES {
                return Ok(Some(frame));
            }
        }
        match dimension_below(*max_dimension) {
            Some(next) => *max_dimension = next,
            None => return Ok(None),
        }
    }
}

async fn shot(
    connection: &Connection,
    max_dimension: u32,
    quality: u32,
) -> Result<StillFrame, CoreError> {
    let request = pb::ScreenshotRequest {
        source: None,
        region: None,
        format: pb::ImageFormat::Jpeg as i32,
        quality,
        max_dimension,
        include_cursor: true,
    };
    let mut computer = connection.client().computer();
    let limit = connection.timeouts().request;
    let response = connection
        .request(limit, || computer.screenshot(request))
        .await?
        .into_inner();
    let size = response.image_size.unwrap_or_default();
    Ok(StillFrame {
        image: response.image,
        width: size.width,
        height: size.height,
    })
}

impl Runner {
    pub(super) fn schedule_still(&mut self) {
        if matches!(self.active, Some(Active::Stills)) {
            self.next_still = Some(Instant::now() + self.profile.still_interval());
        }
    }

    pub(super) async fn flush_pending(&mut self) {
        let Some(frame) = self.pending_still.take() else {
            return;
        };
        if !matches!(self.active, Some(Active::Stills)) {
            return;
        }
        self.send_still(frame).await;
        self.schedule_still();
    }

    async fn send_still(&mut self, frame: StillFrame) {
        let now = Instant::now();
        if let Some((last_bytes, last_at)) = &self.last_still
            && *last_bytes == frame.image
            && now.saturating_duration_since(*last_at) < STILL_HOLD
        {
            return;
        }
        let size = (frame.width, frame.height);
        if let Some(previous) = self.last_still_size
            && previous != size
        {
            self.gate.bump_epoch();
        }
        self.last_still_size = Some(size);
        let record = record::frame(
            self.gate.epoch(),
            "jpeg",
            true,
            frame.width,
            frame.height,
            self.hub.now().saturating_mul(1000),
            &frame.image,
        );
        if self.frames.try_send(record).is_ok() {
            self.last_still = Some((frame.image, now));
        }
    }

    pub(super) async fn still_timer(&mut self, now: Instant) -> Option<EndWhy> {
        if let Some(at) = self.next_still
            && at <= now
            && matches!(self.active, Some(Active::Stills))
        {
            self.next_still = None;
            let mut dimension = self.gate.max_dimension();
            let captured = capture(&self.connection, &mut dimension).await;
            self.gate.set_max_dimension(dimension);
            match captured {
                Ok(Some(frame)) => self.pending_still = Some(frame),
                Ok(None) => self.schedule_still(),
                Err(_) => return self.fail_source().await,
            }
        }
        None
    }
}
