//! Drive v3 calls. Every call passes `supportsAllDrives` so Shared Drives work.

use super::GoogleClient;
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const DRIVE: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const FILE_FIELDS: &str = "id,name,webViewLink,appProperties,createdTime";
pub const SPREADSHEET_MIME: &str = "application/vnd.google-apps.spreadsheet";
pub const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveFile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub web_view_link: Option<String>,
    #[serde(default)]
    pub app_properties: HashMap<String, String>,
}

/// Escapes a value for use inside a single-quoted Drive query string.
pub fn q_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

impl GoogleClient {
    pub async fn drive_copy(
        &self,
        file_id: &str,
        name: &str,
        parent: &str,
        app_properties: &HashMap<String, String>,
    ) -> Result<DriveFile> {
        let body = json!({ "name": name, "parents": [parent], "appProperties": app_properties });
        let v = self
            .post(
                &format!("{DRIVE}/{file_id}/copy"),
                &[("supportsAllDrives", "true"), ("fields", FILE_FIELDS)],
                &body,
            )
            .await
            .context("copying the template sheet")?;
        Ok(serde_json::from_value(v)?)
    }

    /// Lists files matching a Drive query, across Shared Drives.
    pub async fn drive_list(&self, q: &str) -> Result<Vec<DriveFile>> {
        let mut files = Vec::new();
        let mut page_token = String::new();
        let fields = format!("nextPageToken,files({FILE_FIELDS})");
        loop {
            let mut query = vec![
                ("q", q),
                ("fields", fields.as_str()),
                ("supportsAllDrives", "true"),
                ("includeItemsFromAllDrives", "true"),
                ("corpora", "allDrives"),
                ("orderBy", "createdTime desc"),
                ("pageSize", "100"),
            ];
            if !page_token.is_empty() {
                query.push(("pageToken", page_token.as_str()));
            }
            let v = self.get(DRIVE, &query).await?;
            if let Some(list) = v["files"].as_array() {
                for f in list {
                    files.push(serde_json::from_value(f.clone())?);
                }
            }
            match v["nextPageToken"].as_str() {
                Some(t) => page_token = t.to_string(),
                None => break,
            }
        }
        Ok(files)
    }

    pub async fn drive_update_app_properties(&self, file_id: &str, props: &HashMap<String, String>) -> Result<()> {
        self.patch(
            &format!("{DRIVE}/{file_id}"),
            &[("supportsAllDrives", "true")],
            &json!({ "appProperties": props }),
        )
        .await?;
        Ok(())
    }

    pub async fn drive_find_or_create_folder(&self, name: &str, parent: &str) -> Result<DriveFile> {
        let q = format!(
            "'{}' in parents and name = '{}' and mimeType = '{FOLDER_MIME}' and trashed = false",
            q_escape(parent),
            q_escape(name)
        );
        if let Some(existing) = self.drive_list(&q).await?.into_iter().next() {
            return Ok(existing);
        }
        let body = json!({ "name": name, "mimeType": FOLDER_MIME, "parents": [parent] });
        let v = self
            .post(DRIVE, &[("supportsAllDrives", "true"), ("fields", FILE_FIELDS)], &body)
            .await
            .with_context(|| format!("creating folder {name}"))?;
        Ok(serde_json::from_value(v)?)
    }

    pub async fn drive_upload(&self, name: &str, mime: &str, bytes: Vec<u8>, parent: &str) -> Result<DriveFile> {
        let boundary = format!("risen{}", rand::random::<u64>());
        let metadata = json!({ "name": name, "parents": [parent] }).to_string();
        let mut body = Vec::with_capacity(bytes.len() + 512);
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n").as_bytes(),
        );
        body.extend_from_slice(format!("--{boundary}\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
        body.extend_from_slice(&bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let v = self
            .post_raw(
                UPLOAD,
                &[("uploadType", "multipart"), ("supportsAllDrives", "true"), ("fields", FILE_FIELDS)],
                &format!("multipart/related; boundary={boundary}"),
                body,
            )
            .await
            .with_context(|| format!("uploading {name}"))?;
        Ok(serde_json::from_value(v)?)
    }

    /// Makes the file viewable by anyone with the link.
    /// Moves a file to the trash (recoverable for 30 days).
    pub async fn drive_trash(&self, file_id: &str) -> Result<()> {
        self.patch(&format!("{DRIVE}/{file_id}"), &[("supportsAllDrives", "true")], &json!({ "trashed": true }))
            .await?;
        Ok(())
    }

    pub async fn drive_share_anyone_reader(&self, file_id: &str) -> Result<()> {
        let body: Value = json!({ "type": "anyone", "role": "reader" });
        self.post(&format!("{DRIVE}/{file_id}/permissions"), &[("supportsAllDrives", "true")], &body)
            .await?;
        Ok(())
    }
}
