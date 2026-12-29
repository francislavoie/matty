//! Slash commands, over the demo workspace: it has no server to run them.

use super::App;
use crate::api::actions;
use crate::api::commands::{SendStep, commands_for, send_line};
use crate::api::rows::{ChannelKind, CoreEvent};
use crate::session::DEMO_KEY;

fn lines(channel: &str, text: &str) -> Vec<String> {
    let rows = commands_for(channel.to_owned(), String::new(), text.to_owned());
    rows.into_iter().map(|row| row.line).collect()
}

fn send(channel: &str, root: &str, text: &str) -> SendStep {
    send_line(
        DEMO_KEY.to_owned(),
        channel.to_owned(),
        root.to_owned(),
        text.to_owned(),
    )
    .unwrap()
}

#[test]
fn a_line_is_a_message_or_something_to_do() {
    let app = App::open();
    let channels = app.channels();
    let channel = channels
        .iter()
        .find(|row| row.kind == ChannelKind::Public && row.can_leave)
        .unwrap();
    let id = channel.id.as_str();
    let message = |text: &str| SendStep::Message { text: text.into() };
    assert_eq!(send(id, "", "Hello /there"), message("Hello /there"));
    assert_eq!(send(id, "", "/code x"), message("```\nx\n```"));
    let terms = String::from("icons");
    assert_eq!(send(id, "", "/search icons"), SendStep::Search { terms });
    assert_eq!(send(id, "", "/settings"), SendStep::Settings);
    assert_eq!(send(id, "", "/logout"), SendStep::SignOut);
    assert_eq!(send(id, "", "/leave"), SendStep::Leave);
    assert!(matches!(send(id, "", "/away"), SendStep::Done { .. }));

    // The rest needs a server, and says so where it was typed.
    for (root, line) in [("", "/shrug"), ("", "/collapse"), ("thread", "/leave")] {
        assert_eq!(send(id, root, line), SendStep::Wait, "{line}");
        let problem = app.until(|event| match event {
            CoreEvent::CommandRan {
                channel_id,
                root_id,
                problem,
                ..
            } if channel_id == id && root_id == root => problem,
            _ => None,
        });
        assert!(!problem.is_empty(), "{line}");
    }
}

#[test]
fn only_what_this_phone_and_channel_have_is_listed() {
    let app = App::open();
    let channels = app.channels();
    let public = |can_leave| {
        channels
            .iter()
            .find(|row| row.kind == ChannelKind::Public && row.can_leave == can_leave)
    };
    let one = public(true).unwrap();
    assert_eq!(lines(&one.id, "/le"), ["/leave"]);
    assert_eq!(lines(&one.id, "/SH"), ["/shrug"]);
    assert!(lines(&one.id, "/collapse").is_empty());
    assert!(lines(&one.id, "le").is_empty());

    // Nobody leaves the team's first channel.
    if let Some(first) = public(false) {
        actions::open_channel(first.id.clone());
        app.until(|event| match event {
            CoreEvent::About { channel_id, .. } if channel_id == first.id => Some(()),
            _ => None,
        });
        assert!(lines(&first.id, "/le").is_empty());
    }
}
