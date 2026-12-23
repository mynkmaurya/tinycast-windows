use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const EXTENSION_API_VERSION: &str = "1.0.0";
pub const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Length-prefixed JSON pipe codec matching `Sources/ProcessIO/PipeFraming.swift` (4-byte LE + JSON).
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> io::Result<()> {
    let payload = serde_json::to_vec(value).map_err(io::Error::other)?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame exceeds limit"));
    }
    let len = (payload.len() as u32).to_le_bytes();
    writer.write_all(&len)?;
    writer.write_all(&payload)?;
    writer.flush()
}

pub fn read_frame<R: Read, T: for<'de> Deserialize<'de>>(reader: &mut R) -> io::Result<Option<T>> {
    let mut first = [0u8; 1];
    let n = reader.read(&mut first)?;
    if n == 0 {
        return Ok(None);
    }
    let mut rest_len = [0u8; 3];
    reader.read_exact(&mut rest_len)?;
    let len = u32::from_le_bytes([first[0], rest_len[0], rest_len[1], rest_len[2]]) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid frame length"));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let value = serde_json::from_slice(&buf).map_err(io::Error::other)?;
    Ok(Some(value))
}

/// Extension manifest (`Contents/Resources/extension.json` / `extension.json` inside `.tcext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub icon: String,
    pub commands: Vec<ExtensionCommandSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommandSpec {
    pub name: String,
    pub title: String,
    pub mode: ExtensionMode,
    #[serde(default)]
    pub subtitle: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExtensionMode {
    View,
    NoView,
    MenuBar,
}

/// Wire messages matching `ExtensionWire+Messages.generated.swift`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToExtension {
    Start {
        api: String,
        command: String,
        appearance: String,
        locale: String,
        #[serde(default)]
        arguments: std::collections::HashMap<String, String>,
    },
    Event {
        revision: u64,
        action: String,
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        item_id: Option<String>,
    },
    Stop {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ExtensionUi {
    List {
        #[serde(default)]
        search_placeholder: Option<String>,
        items: Vec<ExtensionListItem>,
    },
    Detail {
        markdown: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionListItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub accessory: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToMainApp {
    Render { revision: u64, ui: ExtensionUi },
    Finish { hud: Option<String> },
    Error { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrips_length_prefixed_extension_wire_frame() {
        let msg = ToMainApp::Finish {
            hud: Some("Copied".into()),
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &msg).unwrap();
        let len = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        assert_eq!(len + 4, buf.len());
        let decoded: ToMainApp = read_frame(&mut Cursor::new(&buf)).unwrap().unwrap();
        match decoded {
            ToMainApp::Finish { hud } => assert_eq!(hud.as_deref(), Some("Copied")),
            _ => panic!("unexpected frame"),
        }
    }
}
