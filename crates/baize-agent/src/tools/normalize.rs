use crate::session::AgentSession;
use serde_json::{json, Value};

/// Map common LLM-hallucinated tool names to canonical handlers.
pub fn normalize_tool_name(name: &str) -> &str {
    match name {
        "capture_search_area" | "set_search_target" | "set_search_area" | "capture_target"
        | "set_target_path" => "set_target",
        _ => name,
    }
}

pub fn is_set_target_tool(name: &str) -> bool {
    normalize_tool_name(name) == "set_target"
}

/// Fill `path` for set_target when the model omitted args but the user already mentioned a drive/image.
pub fn enrich_set_target_args(mut args: Value, session: &AgentSession) -> Value {
    if path_arg(&args).is_some() {
        return args;
    }
    for key in ["path", "area", "target", "image", "location"] {
        if let Some(p) = args.get(key).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
        {
            args["path"] = json!(p);
            return args;
        }
    }
    if let Some(path) = guess_target_path_from_session(session) {
        args["path"] = json!(path);
    }
    args
}

fn path_arg(args: &Value) -> Option<String> {
    args.get("path")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn guess_target_path_from_session(session: &AgentSession) -> Option<String> {
    if let Some(p) = session
        .target_display
        .as_deref()
        .and_then(find_drive_or_image_path)
    {
        return Some(p);
    }
    if let Some(p) = session
        .intent
        .as_deref()
        .and_then(find_drive_or_image_path)
    {
        return Some(p);
    }
    for msg in session.messages.iter().rev().take(12) {
        if msg.role == "user" {
            if let Some(p) = find_drive_or_image_path(&msg.content) {
                return Some(p);
            }
        }
    }
    None
}

fn find_drive_or_image_path(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let trimmed = token.trim_matches(|c: char| {
            matches!(
                c,
                '，' | '。' | ',' | '.' | ';' | '；' | '"' | '\'' | '(' | ')' | '（' | '）' | '「' | '」'
            )
        });
        if trimmed.len() >= 2 {
            let bytes = trimmed.as_bytes();
            if bytes.get(1) == Some(&b':') && bytes[0].is_ascii_alphabetic() {
                let lower = trimmed.to_ascii_lowercase();
                if trimmed.contains('\\')
                    || trimmed.contains('/')
                    || lower.ends_with(".img")
                    || lower.ends_with(".dd")
                    || lower.ends_with(".raw")
                    || trimmed.len() <= 3
                {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

pub fn tool_failure_hint(requested_tool: &str, error: &str) -> String {
    if error.contains("unknown tool") {
        if is_set_target_tool(requested_tool) || requested_tool.contains("target") {
            return "Use set_target with {\"path\":\"D:\"} or an image path.".into();
        }
        return "Call only tools listed in the current phase tool list.".into();
    }
    if error.contains("path is required") {
        return "Provide {\"path\":\"X:/image.img\"} or ask the user for the drive/image path."
            .into();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_hallucinated_target_tools() {
        assert_eq!(normalize_tool_name("capture_search_area"), "set_target");
    }

    #[test]
    fn finds_image_path_in_clues() {
        let mut session = AgentSession::new("/tmp/out".into(), 1, None);
        session.intent = Some("发票，PDF格式，镜像路径 x:/usb.img".into());
        assert_eq!(
            guess_target_path_from_session(&session).as_deref(),
            Some("x:/usb.img")
        );
    }
}
