use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: Uuid,
    pub name: String,
    pub text: String,
    pub keyword: Option<String>,
}

impl Snippet {
    pub fn new(name: impl Into<String>, text: impl Into<String>, keyword: Option<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            text: text.into(),
            keyword,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingArgument {
    pub name: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpansionResult {
    pub text: String,
    pub cursor_offset_from_end: Option<usize>,
    pub missing_arguments: Vec<MissingArgument>,
    pub reads_selection: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueEncoding {
    None,
    PercentEncoding,
}

pub struct ExpansionContext<'a> {
    pub clipboard_history: &'a [String],
    pub selection: &'a str,
    pub now: DateTime<Local>,
    pub uuid_fn: fn() -> String,
}

impl<'a> Default for ExpansionContext<'a> {
    fn default() -> Self {
        Self {
            clipboard_history: &[],
            selection: "",
            now: Local::now(),
            uuid_fn: || Uuid::new_v4().to_string(),
        }
    }
}

const MAX_SNIPPET_DEPTH: usize = 5;

pub fn expand_snippet(
    target: &Snippet,
    all_snippets: &[Snippet],
    ctx: &ExpansionContext<'_>,
    user_args: &HashMap<String, String>,
) -> ExpansionResult {
    let mut visited = HashSet::new();
    visited.insert(target.id);
    expand_internal(&target.text, all_snippets, ctx, user_args, ValueEncoding::None, 0, &mut visited)
}

pub fn expand_template(
    text: &str,
    ctx: &ExpansionContext<'_>,
    user_args: &HashMap<String, String>,
    encoding: ValueEncoding,
) -> ExpansionResult {
    let mut visited = HashSet::new();
    expand_internal(text, &[], ctx, user_args, encoding, 0, &mut visited)
}

fn expand_internal(
    text: &str,
    all_snippets: &[Snippet],
    ctx: &ExpansionContext<'_>,
    user_args: &HashMap<String, String>,
    encoding: ValueEncoding,
    depth: usize,
    visited: &mut HashSet<Uuid>,
) -> ExpansionResult {
    let mut out = String::new();
    let mut cursor_char_pos: Option<usize> = None;
    let mut missing = Vec::new();
    let mut missing_seen = HashSet::new();
    let mut reads_selection = false;

    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let token = after_open[..close].trim();
        rest = &after_open[close + 1..];

        match token {
            "cursor" => {
                if cursor_char_pos.is_none() {
                    cursor_char_pos = Some(out.chars().count());
                }
            }
            "clipboard" => {
                let v = ctx.clipboard_history.first().map(String::as_str).unwrap_or("");
                out.push_str(&encode_value(v, encoding));
            }
            t if t.starts_with("clipboard:") => {
                let idx = t["clipboard:".len()..]
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0);
                let v = ctx.clipboard_history.get(idx).map(String::as_str).unwrap_or("");
                out.push_str(&encode_value(v, encoding));
            }
            "selection" => {
                reads_selection = true;
                out.push_str(&encode_value(ctx.selection, encoding));
            }
            "date" => out.push_str(&encode_value(&ctx.now.format("%Y-%m-%d").to_string(), encoding)),
            "time" => out.push_str(&encode_value(&ctx.now.format("%H:%M").to_string(), encoding)),
            "datetime" => out.push_str(&encode_value(
                &ctx.now.format("%Y-%m-%d %H:%M").to_string(),
                encoding,
            )),
            "day" => out.push_str(&encode_value(&ctx.now.format("%A").to_string(), encoding)),
            "uuid" => out.push_str(&encode_value(&(ctx.uuid_fn)(), encoding)),
            t if t.starts_with("snippet:") => {
                let name = t["snippet:".len()..].trim();
                if depth < MAX_SNIPPET_DEPTH {
                    if let Some(nested) = all_snippets
                        .iter()
                        .find(|s| s.name.eq_ignore_ascii_case(name) && !visited.contains(&s.id))
                    {
                        visited.insert(nested.id);
                        let sub = expand_internal(
                            &nested.text,
                            all_snippets,
                            ctx,
                            user_args,
                            encoding,
                            depth + 1,
                            visited,
                        );
                        visited.remove(&nested.id);
                        if cursor_char_pos.is_none() {
                            if let Some(sub_cursor) = sub.cursor_offset_from_end {
                                let sub_chars = sub.text.chars().count();
                                cursor_char_pos = Some(out.chars().count() + sub_chars - sub_cursor);
                            }
                        }
                        out.push_str(&sub.text);
                        reads_selection |= sub.reads_selection;
                        for arg in sub.missing_arguments {
                            if missing_seen.insert(arg.name.clone()) {
                                missing.push(arg);
                            }
                        }
                        continue;
                    }
                }
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
            t if t == "argument" || t.starts_with("argument ") => {
                let spec = parse_argument_token(t);
                if let Some(val) = user_args.get(&spec.name).filter(|v| !v.is_empty()) {
                    out.push_str(&encode_value(val, encoding));
                } else if let Some(def) = spec.default {
                    out.push_str(&encode_value(&def, encoding));
                } else if missing_seen.insert(spec.name.clone()) {
                    missing.push(MissingArgument {
                        name: spec.name,
                        options: spec.options,
                    });
                }
            }
            _ => {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
        }
    }
    out.push_str(rest);

    let total_chars = out.chars().count();
    ExpansionResult {
        text: out,
        cursor_offset_from_end: cursor_char_pos.map(|pos| total_chars.saturating_sub(pos)),
        missing_arguments: missing,
        reads_selection,
    }
}

struct ArgSpec {
    name: String,
    default: Option<String>,
    options: Vec<String>,
}

fn parse_argument_token(token: &str) -> ArgSpec {
    let mut name = "Argument".to_string();
    let mut default = None;
    let mut options = Vec::new();
    let body = token.strip_prefix("argument").unwrap_or("").trim();
    for part in split_quoted_attrs(body) {
        if let Some((k, v)) = part.split_once('=') {
            let v = v.trim_matches('"').trim_matches('\'').to_string();
            match k.trim() {
                "name" if !v.is_empty() => name = v,
                "default" => default = Some(v),
                "options" => {
                    options = v
                        .split(',')
                        .map(|o| o.trim().to_string())
                        .filter(|o| !o.is_empty())
                        .collect();
                }
                _ => {}
            }
        }
    }
    ArgSpec {
        name,
        default,
        options,
    }
}

fn split_quoted_attrs(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => {
                quote = None;
                current.push(ch);
            }
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                current.push(ch);
            }
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn encode_value(value: &str, encoding: ValueEncoding) -> String {
    match encoding {
        ValueEncoding::None => value.to_string(),
        ValueEncoding::PercentEncoding => {
            let mut encoded = String::with_capacity(value.len());
            for byte in value.bytes() {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                    encoded.push(byte as char);
                } else {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            encoded
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_builtins_nested_and_cursor() {
        let base = Snippet::new("sig", "-- {argument name=\"who\" default=\"Team\"}", None);
        let mail = Snippet::new(
            "greet",
            "Hi {argument name=\"recipient\"}, {cursor}\n{snippet:sig}",
            Some("!greet".into()),
        );
        let ctx = ExpansionContext {
            clipboard_history: &["hello world".into()],
            selection: "sel",
            now: Local::now(),
            uuid_fn: || "0000-uuid".into(),
        };
        let mut args = HashMap::new();
        args.insert("recipient".into(), "Alex".into());
        let res = expand_snippet(&mail, &[base, mail.clone()], &ctx, &args);
        assert_eq!(res.text, "Hi Alex, \n-- Team");
        assert_eq!(res.cursor_offset_from_end, Some("\n-- Team".chars().count()));
        assert!(res.missing_arguments.is_empty());
    }

    #[test]
    fn percent_encodes_for_quicklinks() {
        let ctx = ExpansionContext::default();
        let mut args = HashMap::new();
        args.insert("Argument".into(), "rust win32".into());
        let res = expand_template(
            "https://duckduckgo.com/?q={argument}",
            &ctx,
            &args,
            ValueEncoding::PercentEncoding,
        );
        assert_eq!(res.text, "https://duckduckgo.com/?q=rust%20win32");
    }
}
