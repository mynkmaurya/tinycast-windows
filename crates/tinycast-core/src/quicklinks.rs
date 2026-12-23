use crate::snippets::{expand_template, ExpansionContext, ValueEncoding};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuicklinkDestination {
    Web(String),
    Network(String),
    Deeplink(String),
    Path(String),
}

impl QuicklinkDestination {
    pub fn detect(raw: &str, home_dir: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(path) = detect_windows_or_tilde_path(trimmed, home_dir) {
            return Some(Self::Path(path));
        }
        if let Some(scheme) = extract_scheme(trimmed) {
            if scheme == "file" {
                let path = trimmed.trim_start_matches("file:///").replace('/', "\\");
                return Some(Self::Path(path));
            }
            if scheme == "http" || scheme == "https" {
                return Some(Self::Web(trimmed.replace(' ', "%20")));
            }
            if matches!(
                scheme.as_str(),
                "smb" | "afp" | "nfs" | "ftp" | "sftp" | "ftps"
            ) {
                return Some(Self::Network(trimmed.to_string()));
            }
            return Some(Self::Deeplink(trimmed.to_string()));
        }
        if looks_like_bare_host(trimmed) {
            return Some(Self::Web(format!("https://{}", trimmed.replace(' ', "%20"))));
        }
        None
    }

    pub fn uses_url_encoding(raw: &str, home_dir: &str) -> bool {
        detect_windows_or_tilde_path(raw.trim(), home_dir).is_none()
    }
}

fn detect_windows_or_tilde_path(value: &str, home_dir: &str) -> Option<String> {
    // Windows drive letter path (e.g. C:\Users\...) or UNC (\\server\share)
    let bytes = value.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/') {
        return Some(value.to_string());
    }
    if value.starts_with("\\\\") || value.starts_with('/') {
        return Some(value.to_string());
    }
    let home = home_dir.trim_end_matches(['\\', '/']);
    if value == "~" {
        return Some(home.to_string());
    }
    if let Some(rest) = value.strip_prefix("~/").or_else(|| value.strip_prefix("~\\")) {
        return Some(format!("{home}\\{rest}"));
    }
    None
}

fn extract_scheme(value: &str) -> Option<String> {
    let colon = value.find(':')?;
    let cand = &value[..colon];
    if cand.len() <= 1 {
        // Excludes single-letter Windows drive paths like `C:`
        return None;
    }
    let mut chars = cand.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-')
    {
        return None;
    }
    let rem = &value[colon + 1..];
    if rem.is_empty() || rem.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(cand.to_ascii_lowercase())
}

fn looks_like_bare_host(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) {
        return false;
    }
    let host_part = value
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(value);
    let host = if let Some((h, port)) = host_part.split_once(':') {
        if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        h
    } else {
        host_part
    };
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) {
        return false;
    }
    let tld = labels.last().copied().unwrap_or("");
    tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quicklink {
    pub id: Uuid,
    pub name: String,
    pub link: String,
    pub open_with: Option<String>,
    pub is_enabled: bool,
    pub shows_in_root_search: bool,
    pub pinned_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl Quicklink {
    pub fn new(name: impl Into<String>, link: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            link: link.into(),
            open_with: None,
            is_enabled: true,
            shows_in_root_search: true,
            pinned_at: None,
            created_at: Utc::now(),
        }
    }

    pub fn resolve_target(
        &self,
        args: &HashMap<String, String>,
        home_dir: &str,
        ctx: &ExpansionContext<'_>,
    ) -> Result<String, Vec<String>> {
        let encoding = if QuicklinkDestination::uses_url_encoding(&self.link, home_dir) {
            ValueEncoding::PercentEncoding
        } else {
            ValueEncoding::None
        };
        let expanded = expand_template(&self.link, ctx, args, encoding);
        if !expanded.missing_arguments.is_empty() {
            return Err(expanded
                .missing_arguments
                .into_iter()
                .map(|m| m.name)
                .collect());
        }
        Ok(expanded.text)
    }
}

/// Converts Raycast `{Query}` placeholders to Tinycast `{argument}`.
pub fn rewrite_raycast_link(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let body = after[..close].trim();
        let head_end = body
            .find(|c: char| c.is_whitespace() || c == '=' || c == '|')
            .unwrap_or(body.len());
        if body[..head_end].eq_ignore_ascii_case("query") {
            out.push_str("{argument");
            out.push_str(&body[head_end..]);
            out.push('}');
        } else {
            out.push('{');
            out.push_str(&after[..close]);
            out.push('}');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_windows_paths_and_bare_hosts() {
        assert_eq!(
            QuicklinkDestination::detect(r"C:\Users\Dev\Notes", r"C:\Users\Dev"),
            Some(QuicklinkDestination::Path(r"C:\Users\Dev\Notes".into()))
        );
        assert_eq!(
            QuicklinkDestination::detect("github.com/abue-ammar/tinycast", r"C:\Users\Dev"),
            Some(QuicklinkDestination::Web(
                "https://github.com/abue-ammar/tinycast".into()
            ))
        );
        assert_eq!(
            rewrite_raycast_link("https://google.com/search?q={Query}"),
            "https://google.com/search?q={argument}"
        );
    }
}
