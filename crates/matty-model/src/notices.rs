//! What a notification takes from the post it is about.

use matty_api::models::Post;

/// A post's text as its notification shows it: plain, without the Markdown,
/// its emoji drawn, blank lines closed up; or what it attached when it has no
/// text.
pub fn preview(message: &str, files: usize) -> String {
    let message = matty_markdown::mattermost_strong(message);
    let plain = matty_markdown::to_plain(&matty_markdown::parse(&message));
    let plain = crate::emoji::with_glyphs(&plain);
    let lines: Vec<&str> = plain
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    if !lines.is_empty() {
        return lines.join("\n");
    }
    match files {
        0 => String::new(),
        1 => "Sent a file".to_owned(),
        count => format!("Sent {count} files"),
    }
}

/// A system message saying someone added the user to the channel: the one
/// system message that notifies.
pub fn says_added(post: &Post, me: &str) -> bool {
    post.kind == "system_add_to_channel"
        && post
            .props
            .get("addedUserId")
            .and_then(serde_json::Value::as_str)
            == Some(me)
}

/// Whether a post has this prop set the way JavaScript reads it as true.
pub fn has(post: &Post, prop: &str) -> bool {
    match post.props.get(prop) {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(set)) => *set,
        Some(serde_json::Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(serde_json::Value::String(text)) => !text.is_empty(),
        Some(serde_json::Value::Array(_) | serde_json::Value::Object(_)) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_previews_plain_text() {
        assert_eq!(
            preview(
                "**Done** and live :tada:\n\nsee [the PR](https://x.test/1)",
                0
            ),
            "Done and live 🎉\nsee the PR"
        );
        assert_eq!(preview("", 1), "Sent a file");
        assert_eq!(preview("", 3), "Sent 3 files");
        assert_eq!(preview("", 0), "");
    }
}
