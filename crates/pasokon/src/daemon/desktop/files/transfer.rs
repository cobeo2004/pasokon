//! Desktop file transfers used by the read, write and copy tools.

use cua_spacesd_client::{DownloadOptions, Error as ClientError, UploadOptions, pb};
use pasokon_core::{CoreError, Limits, check_file_size};

use super::super::connections::Connection;

/// Downloads a desktop file into memory, up to the limit plus one byte.
pub(crate) async fn download(
    connection: &Connection,
    path: &str,
    limits: Limits,
) -> Result<Vec<u8>, CoreError> {
    let length = limits.max_file_bytes.saturating_add(1);
    let transfer = connection.timeouts().transfer;
    let client = connection.client().clone();
    let file_path = path.to_string();
    let bytes = connection
        .request_file(transfer, || async move {
            let mut bytes = Vec::new();
            let options = DownloadOptions {
                length,
                ..Default::default()
            };
            client
                .download_with(&file_path, options, &mut bytes)
                .await?;
            Ok::<_, ClientError>(bytes)
        })
        .await?;
    check_file_size(bytes.len() as u64, &limits)?;
    Ok(bytes)
}

/// Uploads bytes to a desktop file once, without resumable fallback.
pub(crate) async fn upload(
    connection: &Connection,
    path: &str,
    bytes: Vec<u8>,
) -> Result<u64, CoreError> {
    let options = UploadOptions {
        mode: pb::WriteMode::Overwrite,
        create_parents: true,
        resumable: Some(false),
        ..Default::default()
    };
    let transfer = connection.timeouts().transfer;
    let client = connection.client().clone();
    let file_path = path.to_string();
    let uploaded = connection
        .request_file(transfer, || async move {
            client.upload(&file_path, bytes, options).await
        })
        .await?;
    Ok(uploaded.size)
}
