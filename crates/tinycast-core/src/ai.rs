use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiProviderKind {
    OpenAI,
    Anthropic,
    Gemini,
    OpenRouter,
    OpenAICompatible,
}

impl AiProviderKind {
    pub fn default_base_url(&self) -> &'static str {
        match self {
            Self::OpenAI => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::OpenAICompatible => "http://127.0.0.1:11434/v1",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiConnection {
    pub id: Uuid,
    pub name: String,
    pub provider: AiProviderKind,
    pub base_url: String,
    pub models: Vec<String>,
}

/// Validates HTTPS for remote hosts, allowing plain HTTP only on loopback (`localhost`, `127.0.0.1`, `::1`).
pub fn validate_endpoint_url(url: &str) -> Result<(), &'static str> {
    let low = url.trim().to_ascii_lowercase();
    if low.starts_with("https://") {
        return Ok(());
    }
    if let Some(rest) = low.strip_prefix("http://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        if host == "localhost" || host == "127.0.0.1" || rest.starts_with("[::1]") {
            return Ok(());
        }
        return Err("Remote AI endpoints require HTTPS; plain HTTP is restricted to loopback.");
    }
    Err("Unsupported URL scheme; only HTTPS and loopback HTTP are allowed.")
}

/// Redacts saved API keys and bearer tokens before surfacing provider errors in UI/logs.
pub fn redact_secrets(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for &secret in secrets {
        if secret.len() >= 8 {
            out = out.replace(secret, "[redacted]");
        }
    }
    out.chars().take(600).collect()
}

/// Incremental Server-Sent Events parser matching Tinycast's `SSEParser`.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
}

impl SseParser {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some((start, end)) = self.next_boundary() {
            let frame = self.buffer[..start].to_vec();
            self.buffer.drain(..end);
            if let Some(payload) = Self::extract_payload(&frame) {
                out.push(payload);
            }
        }
        out
    }

    pub fn finish(&mut self) -> Vec<String> {
        if self.buffer.is_empty() {
            return Vec::new();
        }
        let rem = std::mem::take(&mut self.buffer);
        Self::extract_payload(&rem).into_iter().collect()
    }

    fn next_boundary(&self) -> Option<(usize, usize)> {
        let lf = self.buffer.windows(2).position(|w| w == b"\n\n");
        let crlf = self.buffer.windows(4).position(|w| w == b"\r\n\r\n");
        match (lf, crlf) {
            (Some(a), Some(b)) => {
                if a < b {
                    Some((a, a + 2))
                } else {
                    Some((b, b + 4))
                }
            }
            (Some(a), None) => Some((a, a + 2)),
            (None, Some(b)) => Some((b, b + 4)),
            (None, None) => None,
        }
    }

    fn extract_payload(frame: &[u8]) -> Option<String> {
        let text = String::from_utf8_lossy(frame).replace("\r\n", "\n");
        let mut lines = Vec::new();
        for line in text.lines() {
            if line.starts_with(':') {
                continue;
            }
            if line == "data" {
                lines.push(String::new());
            } else if let Some(rest) = line.strip_prefix("data:") {
                lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
            }
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_https_except_loopback_and_parses_sse() {
        assert!(validate_endpoint_url("https://api.openai.com/v1").is_ok());
        assert!(validate_endpoint_url("http://127.0.0.1:11434/v1").is_ok());
        assert!(validate_endpoint_url("http://example.com/v1").is_err());

        let mut sse = SseParser::default();
        let payloads = sse.feed(b"data: {\"delta\":\"hi\"}\n\ndata: [DONE]\n\n");
        assert_eq!(payloads, vec!["{\"delta\":\"hi\"}", "[DONE]"]);
    }
}
