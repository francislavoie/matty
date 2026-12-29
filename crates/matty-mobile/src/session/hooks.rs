//! Managing a team's integrations. The rules and sentences are the desktop
//! app's (`matty-app/src/integrations.rs`).

use std::sync::Arc;

use matty_api::ServerCapabilities;
use matty_api::models::{
    Bot, CustomCommand, IncomingWebhook, OAuthApp, OutgoingOAuthConnection, OutgoingWebhook,
};
use matty_model::integrations::Integrations;
use matty_model::integrations::{
    MAX_TRIGGER, TriggerProblem, is_callable, offer, split_list, trigger_problem,
};
use matty_model::rights::INTEGRATIONS;
use matty_model::sidebar::SidebarChannel;
use matty_model::usernames;
use matty_sync::{CommandError, IntegrationChange, Request};

use super::{Session, State, lock};
use crate::api::hooks::{IntegrationKind, IntegrationList, IntegrationMade, IntegrationRow};
use crate::api::integrations::{
    Choice, ChoiceList, ChoiceSource, FieldKind, Filled, FilledValue, FormField, FormProblem,
    TextInput,
};
use crate::api::rows::CoreEvent;

const ANY_CHANNEL: &str = "*";
const CLIENT_CREDENTIALS: &str = "client_credentials";
const PASSWORD_GRANT: &str = "password";
const FORM_CONTENT: &str = "application/x-www-form-urlencoded";

/// What is known of the integrations.
#[derive(Default)]
pub(super) struct Hooks {
    /// The kinds the server has on.
    kinds: Vec<IntegrationKind>,
    /// Those of the team that was asked about last.
    loaded: Arc<Integrations>,
    /// The numbers of the changes a screen waits for, with what they do.
    asked: Vec<(u32, &'static str)>,
}

impl Hooks {
    pub(super) fn know_server(&mut self, server: &ServerCapabilities) {
        self.kinds = [
            (IntegrationKind::Incoming, server.incoming_webhooks),
            (IntegrationKind::Outgoing, server.outgoing_webhooks),
            (IntegrationKind::Commands, server.custom_commands),
            (IntegrationKind::Bots, server.bot_accounts),
            (IntegrationKind::Apps, server.oauth_apps),
            (
                IntegrationKind::Connections,
                server.outgoing_oauth_connections,
            ),
        ]
        .into_iter()
        .filter_map(|(kind, on)| on.then_some(kind))
        .collect();
    }
}

/// An integration as its form has it.
enum Draft {
    Incoming(IncomingWebhook),
    Outgoing(OutgoingWebhook),
    Command(CustomCommand),
    Bot(Bot),
    App(OAuthApp),
    Connection(OutgoingOAuthConnection),
}

/// A copy of the one of `list` with `id`, or an empty one.
fn found<T: Clone + Default>(list: &[T], id: Option<&str>, of: fn(&T) -> &String) -> T {
    let one = id.and_then(|id| list.iter().find(|one| of(one) == id));
    one.cloned().unwrap_or_default()
}

/// What the user filled in, by the names of the fields. A field that was not
/// there leaves what it is for as it is.
struct Typed<'a>(&'a [Filled]);

impl Typed<'_> {
    fn value(&self, name: &str) -> Option<&FilledValue> {
        let field = self.0.iter().find(|field| field.name == name);
        field.map(|field| &field.value)
    }

    fn text(&self, name: &str, to: &mut String) {
        match self.value(name) {
            Some(FilledValue::Text { text }) => text.trim().clone_into(to),
            Some(FilledValue::Chosen { choices }) => {
                *to = choices
                    .first()
                    .map_or_else(String::new, |c| c.value.clone());
            }
            _ => {}
        }
    }

    fn list(&self, name: &str, to: &mut Vec<String>) {
        if let Some(FilledValue::Text { text }) = self.value(name) {
            *to = split_list(text);
        }
    }

    fn check(&self, name: &str, to: &mut bool) {
        if let Some(FilledValue::Check { checked }) = self.value(name) {
            *to = *checked;
        }
    }
}

fn or(text: &mut String, default: &str) {
    if text.is_empty() {
        default.clone_into(text);
    }
}

fn field(name: &str, label: &str, kind: FieldKind) -> FormField {
    FormField {
        name: name.into(),
        label: label.into(),
        hint: String::new(),
        help: String::new(),
        required: true,
        refreshes: false,
        kind,
    }
}

fn text(name: &str, label: &str, hint: &str, input: TextInput, start: &str) -> FormField {
    let kind = FieldKind::Text {
        start: start.into(),
        input,
        long: false,
    };
    FormField {
        hint: hint.into(),
        ..field(name, label, kind)
    }
}

/// Several addresses in one field.
fn addresses(name: &str, label: &str, hint: &str, help: &str, start: &[String]) -> FormField {
    FormField {
        help: help.into(),
        ..text(name, label, hint, TextInput::Link, &start.join(" "))
    }
}

fn menu(name: &str, label: &str, choices: &[(&str, &str)], start: &str) -> FormField {
    let list = ChoiceList {
        source: ChoiceSource::Listed,
        listed: choices
            .iter()
            .map(|(value, label)| Choice {
                value: (*value).into(),
                label: (*label).into(),
            })
            .collect(),
        start: vec![start.into()],
    };
    field(name, label, FieldKind::Menu { list, many: false })
}

fn check(name: &str, label: &str, start: bool) -> FormField {
    field(name, label, FieldKind::Check { start })
}

/// What an integration is called and what it is for, as most kinds have it.
fn names(name: &str, description: &str) -> [FormField; 2] {
    [
        FormField {
            required: false,
            ..text("name", "Name", "Build alerts", TextInput::Words, name)
        },
        FormField {
            required: false,
            ..text(
                "description",
                "Description",
                "What it is for",
                TextInput::Words,
                description,
            )
        },
    ]
}

fn url_problem(url: &str) -> Option<String> {
    (!is_callable(url)).then(|| "Type a URL that starts with http:// or https://".into())
}

fn urls_problem(urls: &[String]) -> Option<String> {
    if urls.is_empty() {
        return Some("Add at least one URL".into());
    }
    urls.iter().find_map(|url| url_problem(url))
}

/// Why the server does not take `username`, of a person or a bot.
pub(super) fn username_problem(username: &str) -> Option<String> {
    usernames::username_problem(username).map(|_| {
        "Use 3 to 22 lowercase letters, numbers, dots, dashes or underscores, starting with a \
         letter"
            .into()
    })
}

fn missing(value: &str, problem: &str) -> Option<String> {
    value.is_empty().then(|| problem.into())
}

impl Draft {
    /// What to fill in, for a new one when it is not `saved`. `own` are the
    /// channels the user can choose from, and `trust` is whether they can have
    /// an app skip its question.
    fn fields(&self, own: &[&SidebarChannel], saved: Option<&Self>, trust: bool) -> Vec<FormField> {
        let channels = |start: &str, others: &[(&str, &str)]| {
            let mut choices = others.to_vec();
            choices.extend(own.iter().map(|c| (c.id.as_str(), c.display_name.as_str())));
            // One made by someone else can be for any channel.
            if !start.is_empty() && !choices.iter().any(|(id, _)| *id == start) {
                choices.push((start, "A channel you're not in"));
            }
            FormField {
                // Any channel takes a trigger word.
                refreshes: !others.is_empty(),
                hint: "Pick a channel".into(),
                ..menu("channel", "Channel", &choices, start)
            }
        };
        match self {
            Self::Incoming(hook) => names(&hook.display_name, &hook.description)
                .into_iter()
                .chain([channels(&hook.channel_id, &[])])
                .collect(),
            Self::Outgoing(hook) => names(&hook.display_name, &hook.description)
                .into_iter()
                .chain([
                    channels(&hook.channel_id, &[(ANY_CHANNEL, "Any public channel")]),
                    FormField {
                        help: "Separate words with commas. Leave empty to send every post in the \
                               channel."
                            .into(),
                        required: hook.channel_id == ANY_CHANNEL,
                        ..text(
                            "words",
                            "Trigger words",
                            "build, deploy",
                            TextInput::Name,
                            &hook.trigger_words.join(", "),
                        )
                    },
                    menu(
                        "when",
                        "Trigger when",
                        &[
                            ("0", "The first word matches exactly"),
                            ("1", "The first word starts with one"),
                        ],
                        &hook.trigger_when.to_string(),
                    ),
                    addresses(
                        "callbacks",
                        "Callback URLs",
                        "https://example.com/outgoing",
                        "Separate URLs with spaces.",
                        &hook.callback_urls,
                    ),
                    menu(
                        "content",
                        "Content type",
                        &[
                            (FORM_CONTENT, FORM_CONTENT),
                            ("application/json", "application/json"),
                        ],
                        &hook.content_type,
                    ),
                ])
                .collect(),
            Self::Command(command) => {
                let mut fields = vec![
                    FormField {
                        help: "Typed after a slash, as in /deploy.".into(),
                        ..text(
                            "trigger",
                            "Command",
                            "deploy",
                            TextInput::Name,
                            &command.trigger,
                        )
                    },
                    FormField {
                        help: "Where the server sends the command.".into(),
                        ..text(
                            "url",
                            "Request URL",
                            "https://example.com/command",
                            TextInput::Link,
                            &command.url,
                        )
                    },
                    menu(
                        "method",
                        "Request method",
                        &[("P", "POST"), ("G", "GET")],
                        &command.method,
                    ),
                ];
                fields.extend(names(&command.display_name, &command.description));
                fields.push(FormField {
                    refreshes: true,
                    ..check(
                        "offered",
                        "List it in the slash command menu",
                        command.auto_complete,
                    )
                });
                if command.auto_complete {
                    fields.push(FormField {
                        required: false,
                        ..text(
                            "hint",
                            "Argument hint",
                            "[service] [version]",
                            TextInput::Name,
                            &command.auto_complete_hint,
                        )
                    });
                }
                fields
            }
            Self::Bot(bot) => [FormField {
                help: "Its @name: 3 to 22 lowercase letters, numbers, dots, dashes or \
                       underscores."
                    .into(),
                ..text(
                    "username",
                    "Username",
                    "build-bot",
                    TextInput::Name,
                    &bot.username,
                )
            }]
            .into_iter()
            .chain(names(&bot.display_name, &bot.description))
            .collect(),
            Self::App(app) => {
                let [_, description] = names("", &app.description);
                let mut fields = vec![
                    text(
                        "name",
                        "Display name",
                        "Build alerts",
                        TextInput::Words,
                        &app.name,
                    ),
                    description,
                    text(
                        "homepage",
                        "Homepage",
                        "https://example.com",
                        TextInput::Link,
                        &app.homepage,
                    ),
                    FormField {
                        required: false,
                        ..text(
                            "icon",
                            "Icon URL",
                            "https://example.com/icon.png",
                            TextInput::Link,
                            &app.icon_url,
                        )
                    },
                    addresses(
                        "callbacks",
                        "Callback URLs",
                        "https://example.com/outgoing",
                        "Where people return after signing in. Separate URLs with spaces.",
                        &app.callback_urls,
                    ),
                ];
                if trust {
                    fields.push(FormField {
                        hint: "Skip asking people to allow the app when they sign in.".into(),
                        ..check("trusted", "Trusted", app.is_trusted)
                    });
                }
                fields
            }
            Self::Connection(connection) => {
                let secret = |name: &str, label: &str, start: &str, kept: bool| FormField {
                    help: if kept {
                        "Leave empty to keep the saved one.".into()
                    } else {
                        String::new()
                    },
                    ..text(name, label, "", TextInput::Password, start)
                };
                let mut fields = vec![
                    text(
                        "name",
                        "Name",
                        "Build alerts",
                        TextInput::Words,
                        &connection.name,
                    ),
                    text(
                        "client-id",
                        "Client ID",
                        "",
                        TextInput::Name,
                        &connection.client_id,
                    ),
                    secret(
                        "client-secret",
                        "Client secret",
                        &connection.client_secret,
                        saved.is_some(),
                    ),
                    text(
                        "token-url",
                        "Token URL",
                        "https://example.com/oauth/token",
                        TextInput::Link,
                        &connection.oauth_token_url,
                    ),
                    FormField {
                        refreshes: true,
                        ..menu(
                            "grant",
                            "Grant type",
                            &[
                                (CLIENT_CREDENTIALS, "Client credentials"),
                                (PASSWORD_GRANT, "Password"),
                            ],
                            &connection.grant_type,
                        )
                    },
                ];
                if connection.grant_type == PASSWORD_GRANT {
                    fields.push(text(
                        "grant-user",
                        "Username",
                        "",
                        TextInput::Name,
                        &connection.credentials_username,
                    ));
                    fields.push(secret(
                        "grant-password",
                        "Password",
                        &connection.credentials_password,
                        saved.is_some_and(Self::has_password),
                    ));
                }
                fields.push(addresses(
                    "audiences",
                    "Audience URLs",
                    "https://example.com/api",
                    "Calls to these URLs use the connection's token. Separate URLs with spaces.",
                    &connection.audiences,
                ));
                fields
            }
        }
    }

    /// The server keeps a password for it.
    fn has_password(&self) -> bool {
        matches!(self, Self::Connection(one) if one.grant_type == PASSWORD_GRANT)
    }

    /// What is wrong, by field. `saved` is the one the server has.
    fn problems(&self, saved: &Self, new: bool) -> Vec<FormProblem> {
        let problems: Vec<(&str, Option<String>)> = match self {
            Self::Incoming(hook) => vec![(
                "channel",
                missing(&hook.channel_id, "Pick the channel its posts land in"),
            )],
            Self::Outgoing(hook) => vec![
                (
                    "words",
                    (hook.channel_id == ANY_CHANNEL && hook.trigger_words.is_empty())
                        .then(|| "Add a trigger word, or pick a channel".into()),
                ),
                ("callbacks", urls_problem(&hook.callback_urls)),
            ],
            Self::Command(command) => vec![
                (
                    "trigger",
                    trigger_problem(&command.trigger).map(|problem| match problem {
                        TriggerProblem::Empty => "Type the word that follows the slash".into(),
                        TriggerProblem::Slash => "Leave out the slash".into(),
                        TriggerProblem::Space => "Use one word, without spaces".into(),
                        TriggerProblem::TooLong => {
                            format!("Use at most {MAX_TRIGGER} characters")
                        }
                    }),
                ),
                ("url", url_problem(&command.url)),
            ],
            Self::Bot(bot) => vec![("username", username_problem(&bot.username))],
            Self::App(app) => vec![
                ("name", missing(&app.name, "Give the app a name")),
                ("homepage", url_problem(&app.homepage)),
                ("callbacks", urls_problem(&app.callback_urls)),
            ],
            Self::Connection(connection) => {
                let password = connection.grant_type == PASSWORD_GRANT;
                vec![
                    (
                        "name",
                        missing(&connection.name, "Give the connection a name"),
                    ),
                    (
                        "client-id",
                        missing(&connection.client_id, "Add the client ID"),
                    ),
                    (
                        "client-secret",
                        missing(&connection.client_secret, "Add the client secret").filter(|_| new),
                    ),
                    ("token-url", url_problem(&connection.oauth_token_url)),
                    (
                        "grant-user",
                        missing(&connection.credentials_username, "Add the username")
                            .filter(|_| password),
                    ),
                    (
                        "grant-password",
                        missing(&connection.credentials_password, "Add the password")
                            .filter(|_| password && !saved.has_password()),
                    ),
                    ("audiences", urls_problem(&connection.audiences)),
                ]
            }
        };
        problems
            .into_iter()
            .filter_map(|(name, problem)| {
                problem.map(|text| FormProblem {
                    name: name.into(),
                    text,
                })
            })
            .collect()
    }

    /// What to ask the server for.
    fn change(self, saved: Self, new: bool, team_id: String) -> IntegrationChange {
        match self {
            Self::Incoming(hook) if new => IntegrationChange::CreateWebhook {
                team_id,
                channel_id: hook.channel_id,
                display_name: hook.display_name,
                description: hook.description,
            },
            Self::Incoming(hook) => IntegrationChange::UpdateWebhook(Box::new(hook)),
            Self::Outgoing(mut hook) => {
                hook.team_id = team_id;
                if hook.channel_id == ANY_CHANNEL {
                    hook.channel_id.clear();
                }
                let hook = Box::new(hook);
                if new {
                    IntegrationChange::CreateOutgoing(hook)
                } else {
                    IntegrationChange::UpdateOutgoing(hook)
                }
            }
            Self::Command(mut command) => {
                command.team_id = team_id;
                command.trigger = command.trigger.to_lowercase();
                if let Self::Command(saved) = saved {
                    offer(&mut command, &saved);
                }
                let command = Box::new(command);
                if new {
                    IntegrationChange::CreateCommand(command)
                } else {
                    IntegrationChange::UpdateCommand(command)
                }
            }
            Self::Bot(bot) if new => IntegrationChange::CreateBot {
                team_id,
                username: bot.username,
                display_name: bot.display_name,
                description: bot.description,
            },
            Self::Bot(bot) => IntegrationChange::UpdateBot {
                team_id,
                bot: Box::new(bot),
            },
            Self::App(app) => {
                let app = Box::new(app);
                if new {
                    IntegrationChange::CreateApp { team_id, app }
                } else {
                    IntegrationChange::UpdateApp { team_id, app }
                }
            }
            Self::Connection(connection) => {
                let connection = Box::new(connection);
                if new {
                    IntegrationChange::CreateConnection {
                        team_id,
                        connection,
                    }
                } else {
                    IntegrationChange::UpdateConnection {
                        team_id,
                        connection,
                    }
                }
            }
        }
    }
}

impl Session {
    pub fn integration_fields(
        &self,
        team_id: &str,
        kind: IntegrationKind,
        id: Option<&str>,
        filled: &[Filled],
    ) -> Vec<FormField> {
        let state = lock(&self.state);
        // Outgoing webhooks only hear public channels.
        let own = state.channels_in(team_id, kind == IntegrationKind::Outgoing);
        let saved = id.map(|_| state.integration(team_id, kind, id, &[]));
        state.integration(team_id, kind, id, filled).fields(
            &own,
            saved.as_ref(),
            state.roles.is_admin(),
        )
    }

    pub fn save_integration(
        &self,
        team_id: &str,
        kind: IntegrationKind,
        id: Option<&str>,
        filled: &[Filled],
        check: bool,
        number: u32,
    ) -> Vec<FormProblem> {
        let new = id.is_none();
        let (saved, draft) = {
            let state = lock(&self.state);
            let as_typed = |filled| state.integration(team_id, kind, id, filled);
            (as_typed(&[]), as_typed(filled))
        };
        let problems = draft.problems(&saved, new);
        if !problems.is_empty() {
            return problems;
        }
        let team_id = team_id.to_owned();
        let change = match draft {
            Draft::Connection(connection) if check => IntegrationChange::ValidateConnection {
                team_id,
                connection: Box::new(connection),
            },
            draft => draft.change(saved, new, team_id),
        };
        self.change_integration(number, change);
        Vec::new()
    }

    pub fn delete_integration(&self, team_id: String, kind: IntegrationKind, id: String) {
        self.change_integration(
            0,
            match kind {
                IntegrationKind::Incoming => IntegrationChange::DeleteWebhook {
                    team_id,
                    hook_id: id,
                },
                IntegrationKind::Outgoing => IntegrationChange::DeleteOutgoing {
                    team_id,
                    hook_id: id,
                },
                IntegrationKind::Commands => IntegrationChange::DeleteCommand {
                    team_id,
                    command_id: id,
                },
                // As in the webapp, where a bot can come back.
                IntegrationKind::Bots => IntegrationChange::SetBotActive {
                    team_id,
                    user_id: id,
                    active: false,
                },
                IntegrationKind::Apps => IntegrationChange::DeleteApp {
                    team_id,
                    app_id: id,
                },
                IntegrationKind::Connections => IntegrationChange::DeleteConnection {
                    team_id,
                    connection_id: id,
                },
            },
        );
    }

    pub fn enable_bot(&self, team_id: String, user_id: String) {
        self.change_integration(
            0,
            IntegrationChange::SetBotActive {
                team_id,
                user_id,
                active: true,
            },
        );
    }

    pub fn new_integration_secret(
        &self,
        team_id: String,
        kind: IntegrationKind,
        id: String,
        number: u32,
    ) {
        let change = if kind == IntegrationKind::Bots {
            let username = {
                let state = lock(&self.state);
                found(&state.hooks.loaded.bots, Some(&id), |bot| &bot.user_id).username
            };
            IntegrationChange::BotToken {
                team_id,
                user_id: id,
                description: format!("Made in Matty for @{username}"),
            }
        } else {
            IntegrationChange::RegenerateAppSecret {
                team_id,
                app_id: id,
            }
        };
        self.change_integration(number, change);
    }

    fn change_integration(&self, number: u32, change: IntegrationChange) {
        if number != 0 {
            let mut state = lock(&self.state);
            state.hooks.asked.push((number, change.action()));
        }
        self.send(Request::ChangeIntegration(number, change));
    }
}

impl State {
    /// Whether the user can manage a team's integrations.
    pub(super) fn may_integrate(&self) -> bool {
        !self.demo
            && !self.hooks.kinds.is_empty()
            && INTEGRATIONS
                .iter()
                .any(|permission| self.roles.grant_in_team(&self.team, permission))
    }

    /// The channels of a team that the user is in, by name.
    fn channels_in(&self, team_id: &str, public: bool) -> Vec<&SidebarChannel> {
        let sections = self.sidebars.get(team_id).into_iter();
        let closed = self.closed.get(team_id).into_iter();
        let mut channels: Vec<&SidebarChannel> = sections
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
            .chain(closed.flat_map(|channels| channels.iter()))
            .filter(|channel| channel.kind == "O" || (!public && channel.kind == "P"))
            .collect();
        channels.sort_by_key(|channel| (channel.display_name.to_lowercase(), &channel.id));
        channels.dedup_by_key(|channel| &channel.id);
        channels
    }

    /// The integration with `id` or a new one, with what the user `filled` in.
    fn integration(
        &self,
        team_id: &str,
        kind: IntegrationKind,
        id: Option<&str>,
        filled: &[Filled],
    ) -> Draft {
        let all = &*self.hooks.loaded;
        let typed = Typed(filled);
        match kind {
            IntegrationKind::Incoming => {
                let mut hook = found(&all.hooks, id, |hook| &hook.id);
                if let Some(first) = self.channels_in(team_id, false).first() {
                    or(&mut hook.channel_id, &first.id);
                }
                typed.text("name", &mut hook.display_name);
                typed.text("description", &mut hook.description);
                typed.text("channel", &mut hook.channel_id);
                Draft::Incoming(hook)
            }
            IntegrationKind::Outgoing => {
                let mut hook = found(&all.outgoing, id, |hook| &hook.id);
                or(&mut hook.channel_id, ANY_CHANNEL);
                or(&mut hook.content_type, FORM_CONTENT);
                let mut when = hook.trigger_when.to_string();
                typed.text("name", &mut hook.display_name);
                typed.text("description", &mut hook.description);
                typed.text("channel", &mut hook.channel_id);
                typed.list("words", &mut hook.trigger_words);
                typed.text("when", &mut when);
                typed.list("callbacks", &mut hook.callback_urls);
                typed.text("content", &mut hook.content_type);
                hook.trigger_when = when.parse().unwrap_or_default();
                Draft::Outgoing(hook)
            }
            IntegrationKind::Commands => {
                let mut command = found(&all.commands, id, |command| &command.id);
                or(&mut command.method, "P");
                typed.text("trigger", &mut command.trigger);
                typed.text("url", &mut command.url);
                typed.text("method", &mut command.method);
                typed.text("name", &mut command.display_name);
                typed.text("description", &mut command.description);
                typed.check("offered", &mut command.auto_complete);
                typed.text("hint", &mut command.auto_complete_hint);
                Draft::Command(command)
            }
            IntegrationKind::Bots => {
                let mut bot = found(&all.bots, id, |bot| &bot.user_id);
                typed.text("username", &mut bot.username);
                typed.text("name", &mut bot.display_name);
                typed.text("description", &mut bot.description);
                Draft::Bot(bot)
            }
            IntegrationKind::Apps => {
                let mut app = found(&all.apps, id, |app| &app.id);
                typed.text("name", &mut app.name);
                typed.text("description", &mut app.description);
                typed.text("homepage", &mut app.homepage);
                typed.text("icon", &mut app.icon_url);
                typed.list("callbacks", &mut app.callback_urls);
                typed.check("trusted", &mut app.is_trusted);
                Draft::App(app)
            }
            IntegrationKind::Connections => {
                let mut connection = found(&all.connections, id, |connection| &connection.id);
                or(&mut connection.grant_type, CLIENT_CREDENTIALS);
                typed.text("name", &mut connection.name);
                typed.text("client-id", &mut connection.client_id);
                typed.text("client-secret", &mut connection.client_secret);
                typed.text("token-url", &mut connection.oauth_token_url);
                typed.text("grant", &mut connection.grant_type);
                typed.text("grant-user", &mut connection.credentials_username);
                typed.text("grant-password", &mut connection.credentials_password);
                typed.list("audiences", &mut connection.audiences);
                if !filled.is_empty() && connection.grant_type != PASSWORD_GRANT {
                    connection.credentials_username.clear();
                    connection.credentials_password.clear();
                }
                Draft::Connection(connection)
            }
        }
    }

    pub(super) fn know_integrations(&mut self, mut all: Arc<Integrations>) -> CoreEvent {
        // A list that did not load keeps what it had.
        if all.failed.is_some() && self.hooks.loaded.team_id == all.team_id {
            let old = self.hooks.loaded.clone();
            Arc::make_mut(&mut all).keep(&old);
        }
        self.hooks.asked.retain(|(number, _)| *number != all.number);
        self.hooks.loaded = all;
        let all = &*self.hooks.loaded;
        let id = all.created.clone().unwrap_or_default();
        let secret = all.secret.clone().or_else(|| {
            let one = Some(id.as_str());
            let hook = all.hooks.iter().find(|hook| hook.id == id);
            hook.map(|hook| format!("{}/hooks/{}", self.server.trim_end_matches('/'), hook.id))
                .or_else(|| Some(found(&all.commands, one, |command| &command.id).token))
                .filter(|token| !token.is_empty())
                .or_else(|| Some(found(&all.outgoing, one, |hook| &hook.id).token))
        });
        CoreEvent::Integrations {
            team_id: all.team_id.clone(),
            number: all.number,
            lists: self
                .hooks
                .kinds
                .iter()
                .map(|kind| IntegrationList {
                    kind: *kind,
                    rows: self.integration_rows(*kind),
                })
                .collect(),
            problem: all
                .failed
                .as_ref()
                .map(|reason| format!("Some of the lists couldn't load. {reason}")),
            made: (all.created.is_some() || all.secret.is_some()).then(|| IntegrationMade {
                id,
                secret: secret.unwrap_or_default(),
            }),
        }
    }

    /// Which changes that a screen waits for did not happen. Without a
    /// connection the error has no number.
    pub(super) fn not_changed(&mut self, error: &CommandError) -> Vec<CoreEvent> {
        let is_it = |(number, does): &mut (u32, &'static str)| match error {
            CommandError::Server { action, target, .. } => {
                action == does && *target == number.to_string()
            }
            CommandError::Offline { action } => action == does,
            CommandError::NotSentYet { .. } => false,
        };
        self.hooks
            .asked
            .extract_if(.., is_it)
            .map(|(number, _)| CoreEvent::IntegrationNotChanged { number })
            .collect()
    }

    fn integration_rows(&self, kind: IntegrationKind) -> Vec<IntegrationRow> {
        let all = &*self.hooks.loaded;
        let row = |id: &str, title: String, detail: String| IntegrationRow {
            id: id.into(),
            title,
            detail,
            off: false,
        };
        let named = |name: &str| match name {
            "" => "Untitled webhook".to_owned(),
            name => name.to_owned(),
        };
        let channel = |id: &str| {
            self.channel(id).map_or_else(
                || "a channel you're not in".to_owned(),
                |channel| channel.display_name.clone(),
            )
        };
        match kind {
            IntegrationKind::Incoming => all
                .hooks
                .iter()
                .filter(|hook| hook.delete_at == 0)
                .map(|hook| {
                    let mut detail = format!("Posts to {}", channel(&hook.channel_id));
                    if !hook.description.is_empty() {
                        detail = format!("{detail} · {}", hook.description);
                    }
                    row(&hook.id, named(&hook.display_name), detail)
                })
                .collect(),
            IntegrationKind::Outgoing => all
                .outgoing
                .iter()
                .filter(|hook| hook.delete_at == 0)
                .map(|hook| {
                    let words = hook.trigger_words.join(", ");
                    let detail = match (hook.channel_id.as_str(), words.as_str()) {
                        ("", words) => format!("Any channel, for {words}"),
                        (id, "") => format!("Every post in {}", channel(id)),
                        (id, words) => format!("In {}, for {words}", channel(id)),
                    };
                    row(&hook.id, named(&hook.display_name), detail)
                })
                .collect(),
            IntegrationKind::Commands => all
                .commands
                .iter()
                .filter(|command| command.delete_at == 0)
                .map(|command| {
                    let mut title = format!("/{}", command.trigger);
                    if !command.display_name.is_empty() {
                        title = format!("{title} · {}", command.display_name);
                    }
                    let detail = match command.description.as_str() {
                        "" => &command.url,
                        description => description,
                    };
                    row(&command.id, title, detail.into())
                })
                .collect(),
            IntegrationKind::Bots => {
                // Those that are on come first, as in the webapp.
                let mut bots: Vec<&Bot> = all.bots.iter().collect();
                bots.sort_by_key(|bot| (bot.delete_at != 0, &bot.username));
                bots.into_iter()
                    .map(|bot| {
                        let mut title = format!("@{}", bot.username);
                        if !bot.display_name.is_empty() {
                            title = format!("{} · {title}", bot.display_name);
                        }
                        let off = bot.delete_at != 0;
                        let detail = match bot.description.as_str() {
                            _ if off => "Disabled",
                            "" => "Bot account",
                            description => description,
                        };
                        IntegrationRow {
                            off,
                            ..row(&bot.user_id, title, detail.into())
                        }
                    })
                    .collect()
            }
            IntegrationKind::Apps => all
                .apps
                .iter()
                .map(|app| {
                    let trusted = if app.is_trusted { " (trusted)" } else { "" };
                    let detail = format!("Client ID: {}", app.id);
                    row(&app.id, format!("{}{trusted}", app.name), detail)
                })
                .collect(),
            IntegrationKind::Connections => all
                .connections
                .iter()
                .map(|one| {
                    let urls = one.audiences.join(", ");
                    let detail = format!("{} for {urls}", one.oauth_token_url);
                    row(&one.id, one.name.clone(), detail)
                })
                .collect(),
        }
    }
}
