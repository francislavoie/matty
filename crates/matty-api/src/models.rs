//! Mattermost data models. Fields Matty does not read yet are ignored when
//! decoding, so new server fields never break Matty.

use serde::{Deserialize, Serialize};

/// A user, as `users/me` and `users/ids` return it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct User {
    /// User id.
    pub id: String,
    /// Username, without `@`.
    pub username: String,
    /// Email address, when the server shows it.
    pub email: String,
    /// Given name.
    pub first_name: String,
    /// Family name.
    pub last_name: String,
    /// Nickname.
    pub nickname: String,
    /// Space-separated role names.
    pub roles: String,
    /// The sign-in service (`""` for email, `ldap`, `gitlab`, `saml`, ...).
    pub auth_service: String,
    /// Milliseconds since the epoch; changes when the avatar changes.
    pub last_picture_update: i64,
    /// Milliseconds since the epoch; nonzero when deactivated.
    pub delete_at: i64,
    /// Whether the user is a bot.
    pub is_bot: bool,
    /// Whether sign-in asks this user for a code from an authenticator
    /// app; the server sends it only for the signed-in user.
    pub mfa_active: bool,
    /// Milliseconds since the epoch the password last changed; the server
    /// sends it only for the signed-in user.
    pub last_password_update: i64,
    /// Job title, when the user set one.
    pub position: String,
    /// `useAutomaticTimezone` (`"true"` or `"false"`), `automaticTimezone`
    /// and `manualTimezone`, each an IANA zone name or empty. Some
    /// endpoints send `null`.
    #[serde(deserialize_with = "null_as_default")]
    pub timezone: std::collections::HashMap<String, String>,
    /// Notification preferences such as `desktop` and `mention_keys`;
    /// the server sends them only for the signed-in user.
    pub notify_props: std::collections::HashMap<String, String>,
    /// Free-form properties. `customStatus` holds the custom status as
    /// JSON. Some endpoints send `null`.
    #[serde(deserialize_with = "null_as_default")]
    pub props: std::collections::HashMap<String, String>,
    /// The server a shared channel brought this person from (Shared
    /// Channels); empty for a local account.
    #[serde(deserialize_with = "null_as_default")]
    pub remote_id: String,
}

impl User {
    /// Whether the user signs in with a password Mattermost keeps rather
    /// than single sign-on; an account switched back from SSO says `email`.
    pub fn signs_in_with_password(&self) -> bool {
        matches!(self.auth_service.as_str(), "" | "email")
    }

    /// The custom status the user set, expired or not; `None` when they
    /// set none or it is cleared.
    pub fn custom_status(&self) -> Option<CustomStatus> {
        let status: CustomStatus = serde_json::from_str(self.props.get("customStatus")?).ok()?;
        (!status.emoji.is_empty() || !status.text.is_empty()).then_some(status)
    }
}

/// A custom status: an emoji and a line of text, and when it clears, as
/// `users/{id}/status/custom` takes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CustomStatus {
    /// An emoji name, such as `calendar`, without colons.
    pub emoji: String,
    /// The text, up to 100 characters.
    pub text: String,
    /// The preset it clears after: `thirty_minutes`, `one_hour`,
    /// `four_hours`, `today`, `this_week` or `date_and_time`; empty when it
    /// does not clear. The server refuses any other word.
    pub duration: String,
    /// When it clears, as RFC 3339; empty when it does not, and then left
    /// out, since the server refuses one that is not a time.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub expires_at: String,
}

impl CustomStatus {
    /// The custom statuses the user set lately, newest first. The server
    /// keeps them as a JSON list in a preference.
    pub fn recent(preferences: &[Preference]) -> Vec<Self> {
        preferences
            .iter()
            .find(|p| p.category == "custom_status" && p.name == "recent_custom_statuses")
            .and_then(|recent| serde_json::from_str(&recent.value).ok())
            .unwrap_or_default()
    }
}

/// A user group (custom or LDAP) that `@name` mentions, from `groups`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Group {
    /// Group id.
    pub id: String,
    /// The handle after `@`; empty for groups nobody can mention.
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    /// The name people read, such as "Developers".
    pub display_name: String,
    /// `custom` or `ldap`.
    pub source: String,
    /// Whether `@name` mentions the group.
    pub allow_reference: bool,
    /// How many people are in it, when asked with `include_member_count`.
    pub member_count: i64,
    /// Milliseconds since the epoch; 0 while the group is live.
    pub delete_at: i64,
}

/// A page of a group's members, from `groups/{id}/members`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct GroupMembers {
    /// The people on this page.
    #[serde(deserialize_with = "null_as_default")]
    pub members: Vec<User>,
    /// How many people the group has in all.
    pub total_member_count: i64,
}

/// The server's custom terms of service (`GET terms_of_service`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TermsOfService {
    /// Changes whenever an admin edits the terms.
    pub id: String,
    /// The terms, in Markdown.
    pub text: String,
}

/// A custom profile attribute an admin defined (`GET
/// custom_profile_attributes/fields`, Enterprise), such as Department.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ProfileField {
    /// Field id, the key of a user's values.
    pub id: String,
    /// Its name, shown unless `attrs.display_name` names it.
    pub name: String,
    /// `text`, `select`, `multiselect`, `date`, `user`, ...
    #[serde(rename = "type")]
    pub kind: String,
    /// How it shows.
    #[serde(deserialize_with = "null_as_default")]
    pub attrs: ProfileFieldAttrs,
    /// Milliseconds since the epoch; nonzero when deleted.
    pub delete_at: i64,
}

/// How a [`ProfileField`] shows.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ProfileFieldAttrs {
    /// The name to show instead of the field's own.
    pub display_name: String,
    /// Where it sorts, lowest first.
    pub sort_order: f64,
    /// `always`, `when_set` (the default) or `hidden`.
    pub visibility: String,
    /// For text: `phone`, `url`, `email` or empty for plain text.
    pub value_type: String,
    /// `source_only` keeps it out of the profile.
    pub access_mode: String,
    /// `admin` when only an admin may change it; empty when people can.
    pub managed: String,
    /// The LDAP attribute it is synced from, if any; a synced field
    /// changes only at its source.
    pub ldap: String,
    /// The SAML attribute it is synced from, if any.
    pub saml: String,
    /// The OpenID Connect claim it is synced from, if any.
    pub openid: String,
    /// A plugin owns it.
    pub protected: bool,
    /// The select has too many options to send, so it can't be edited.
    pub options_omitted: bool,
    /// The choices of a select field.
    #[serde(deserialize_with = "null_as_default")]
    pub options: Vec<ProfileFieldOption>,
}

/// A choice of a select [`ProfileField`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ProfileFieldOption {
    /// Option id, as a user's value holds it.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// What a profile attribute's value is, so the profile can link it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileValueKind {
    /// Plain text.
    #[default]
    Text,
    /// A phone number, opened with `tel:`.
    Phone,
    /// A web address.
    Url,
    /// An email address, opened with `mailto:`.
    Email,
}

/// What reporting a message for review asks (content flagging,
/// `GET content_flagging/flag/config`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct FlagConfig {
    /// The reasons the admin offers, in order.
    #[serde(default, deserialize_with = "null_as_default")]
    pub reasons: Vec<String>,
    /// The reporter must say why.
    #[serde(default, deserialize_with = "null_as_default")]
    pub reporter_comment_required: bool,
}

/// A profile attribute ready to show: its label and value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileAttribute {
    /// The field's display name, or its name when it has none.
    pub label: String,
    /// The value, with a select's option names joined by commas.
    pub value: String,
    /// What the value is.
    pub kind: ProfileValueKind,
}

/// The attributes a user's profile shows, in the admin's order, as the
/// official client's profile card picks them: not `source_only` or
/// `hidden` fields, and fields without a value only when shown `always`.
pub fn profile_attributes(
    fields: &[ProfileField],
    values: &std::collections::HashMap<String, serde_json::Value>,
) -> Vec<ProfileAttribute> {
    let mut fields: Vec<&ProfileField> = fields
        .iter()
        .filter(|field| {
            field.delete_at == 0
                && field.attrs.access_mode != "source_only"
                && field.attrs.visibility != "hidden"
        })
        .collect();
    fields.sort_by(|a, b| a.attrs.sort_order.total_cmp(&b.attrs.sort_order));
    fields
        .into_iter()
        .filter_map(|field| {
            let option = |id: &str| {
                field
                    .attrs
                    .options
                    .iter()
                    .find(|option| option.id == id)
                    .map(|option| option.name.clone())
            };
            let value = match values.get(&field.id) {
                Some(serde_json::Value::String(text)) if field.kind.ends_with("select") => {
                    option(text).unwrap_or_default()
                }
                Some(serde_json::Value::String(text)) => text.trim().to_owned(),
                Some(serde_json::Value::Array(items)) => items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter_map(option)
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            if value.is_empty() && field.attrs.visibility != "always" {
                return None;
            }
            let label = match field.attrs.display_name.trim() {
                "" => field.name.clone(),
                name => name.to_owned(),
            };
            let kind = match (field.kind.as_str(), field.attrs.value_type.as_str()) {
                ("text", "phone") => ProfileValueKind::Phone,
                ("text", "url") => ProfileValueKind::Url,
                ("text", "email") => ProfileValueKind::Email,
                _ => ProfileValueKind::Text,
            };
            Some(ProfileAttribute { label, value, kind })
        })
        .collect()
}

/// When a user accepted which terms (`GET users/{id}/terms_of_service`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct UserTermsOfService {
    /// The terms accepted.
    pub terms_of_service_id: String,
    /// Milliseconds since the epoch.
    pub create_at: i64,
}

/// A session, as `users/{id}/sessions` returns it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Session {
    /// Session id (not the token).
    pub id: String,
    /// Milliseconds since the epoch.
    pub last_activity_at: i64,
    /// What the server read from the device: `os`, `browser`, `platform`
    /// and `isMobile`, among others.
    #[serde(deserialize_with = "null_as_default")]
    pub props: std::collections::HashMap<String, String>,
}

impl Session {
    /// How its device reads: "Mac OS · Chrome", or the platform alone. `None`
    /// when the server could not tell.
    pub fn device(&self) -> Option<String> {
        let prop = |key: &str| {
            self.props
                .get(key)
                .map(|value| value.trim())
                // The server's word for a user agent it could not read.
                .filter(|value| !value.is_empty() && !value.starts_with("Unknown"))
        };
        let browser = prop("browser").map(|browser| browser.split('/').next().unwrap_or(browser));
        let parts: Vec<&str> = [prop("os").or_else(|| prop("platform")), browser]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    /// The server took it for a phone.
    pub fn is_mobile(&self) -> bool {
        self.props
            .get("isMobile")
            .is_some_and(|value| value == "true")
    }
}

/// A team: one the user belongs to, or one open to join.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Team {
    /// Team id.
    pub id: String,
    /// URL name, as in `/{name}/channels/...`.
    pub name: String,
    /// Display name.
    pub display_name: String,
    /// `O` (open) or `I` (invite only).
    #[serde(rename = "type")]
    pub kind: String,
    /// What the team is for; may be empty.
    pub description: String,
    /// Anyone on the server may join it without an invite.
    pub allow_open_invite: bool,
    /// The id in the team's invite link; empty unless the user may invite.
    pub invite_id: String,
    /// Email domains a person must have to join, separated by commas or
    /// spaces; empty for any.
    pub allowed_domains: String,
    /// Milliseconds since the epoch.
    pub last_team_icon_update: i64,
    /// Milliseconds since the epoch; nonzero when archived.
    pub delete_at: i64,
    /// Its membership follows linked LDAP/SAML groups (licensed servers).
    #[serde(deserialize_with = "null_as_default")]
    pub group_constrained: bool,
}

/// The user's membership in a team.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct TeamMember {
    /// Team id.
    pub team_id: String,
    /// User id.
    pub user_id: String,
    /// Space-separated role names.
    pub roles: String,
    /// Whether the team's scheme makes the user its admin.
    pub scheme_admin: bool,
    /// Whether the user is a guest of the team: `team_guest` instead of
    /// `team_user`.
    pub scheme_guest: bool,
    /// Milliseconds since the epoch; nonzero when the user left.
    pub delete_at: i64,
}

/// A channel.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Channel {
    /// Channel id.
    pub id: String,
    /// Owning team; empty for direct and group messages.
    pub team_id: String,
    /// `O` public, `P` private, `D` direct, `G` group.
    #[serde(rename = "type")]
    pub kind: String,
    /// Display name (empty for DMs, which are named after the other user).
    pub display_name: String,
    /// URL name; for a DM, `{user_a}__{user_b}`.
    pub name: String,
    /// Channel header (Markdown).
    pub header: String,
    /// Channel purpose.
    pub purpose: String,
    /// Milliseconds since the epoch of the newest post.
    pub last_post_at: i64,
    /// Milliseconds since the epoch of the newest root post.
    pub last_root_post_at: i64,
    /// Posts in the channel, counting replies.
    pub total_msg_count: i64,
    /// Root posts in the channel.
    pub total_msg_count_root: i64,
    /// Milliseconds since the epoch; nonzero when archived.
    pub delete_at: i64,
    /// Milliseconds since the epoch.
    pub update_at: i64,
    /// Milliseconds since the epoch the channel was made; the sidebar's
    /// recency sort counts a channel with no posts from then.
    pub create_at: i64,
    /// Who made the channel, which its intro names.
    pub creator_id: String,
    /// The channel's banner (Enterprise Advanced), shown under its header.
    pub banner_info: Option<ChannelBanner>,
    /// Shared with other servers (Shared Channels): the sidebar and header
    /// mark it, as the official client does. The server sends `null` for
    /// a channel that was never shared.
    #[serde(deserialize_with = "null_as_default")]
    pub shared: bool,
    /// Membership follows the LDAP or SAML groups linked to it (a
    /// licensed server's group sync): only group members can be added,
    /// and people come and go with their groups.
    #[serde(deserialize_with = "null_as_default")]
    pub group_constrained: bool,
}

/// A channel's banner: a line of text across the channel in a color.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ChannelBanner {
    /// Shown.
    pub enabled: bool,
    /// Markdown, shown on one line.
    pub text: String,
    /// A CSS color, such as `#dd4b39`.
    pub background_color: String,
}

impl ChannelBanner {
    /// The text and color when the banner shows, as the official client
    /// decides: on, with both text and a color.
    pub fn shown(&self) -> Option<(&str, &str)> {
        (self.enabled && !self.text.trim().is_empty() && !self.background_color.is_empty())
            .then_some((self.text.as_str(), self.background_color.as_str()))
    }
}

/// A role and the permissions it grants (`POST roles/names`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Role {
    /// The role's name, such as `channel_user`.
    pub name: String,
    /// Permission names, such as `manage_private_channel_members`.
    pub permissions: Vec<String>,
}

/// The user's membership in a channel, with unread state.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ChannelMember {
    /// Channel id.
    pub channel_id: String,
    /// User id.
    pub user_id: String,
    /// Space-separated role names.
    pub roles: String,
    /// Admin of the channel through its permission scheme; `roles` names
    /// the scheme's admin role too.
    pub scheme_admin: bool,
    /// Milliseconds since the epoch when the user last viewed the channel.
    pub last_viewed_at: i64,
    /// Messages the user has seen, counting replies.
    pub msg_count: i64,
    /// Mentions, counting replies.
    pub mention_count: i64,
    /// Root posts the user has seen (Collapsed Reply Threads).
    pub msg_count_root: i64,
    /// Mentions in root posts (Collapsed Reply Threads).
    pub mention_count_root: i64,
    /// Urgent mentions (message priority).
    pub urgent_mention_count: i64,
    /// Per-channel notification settings (`desktop`, `mark_unread`, ...).
    pub notify_props: std::collections::HashMap<String, String>,
    /// Milliseconds since the epoch.
    pub last_update_at: i64,
}

impl ChannelMember {
    /// Whether the user muted the channel.
    pub fn is_muted(&self) -> bool {
        self.notify_props.get("mark_unread").map(String::as_str) == Some("mention")
    }
}

/// One sidebar category (Favorites, Channels, Direct Messages or custom).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct SidebarCategory {
    /// Category id.
    pub id: String,
    /// User id.
    pub user_id: String,
    /// Team id.
    pub team_id: String,
    /// `favorites`, `channels`, `direct_messages` or `custom`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Display name.
    pub display_name: String,
    /// `alpha`, `recent` or `manual`.
    pub sorting: String,
    /// Whether the category is collapsed.
    pub collapsed: bool,
    /// Whether the category is muted.
    pub muted: bool,
    /// Channel ids in display order.
    pub channel_ids: Vec<String>,
}

/// The user's categories for a team and their order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct SidebarCategories {
    /// Categories.
    pub categories: Vec<SidebarCategory>,
    /// Category ids in display order.
    pub order: Vec<String>,
}

/// One preference row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Preference {
    /// User id.
    pub user_id: String,
    /// Category, such as `display_settings` or `flagged_post`.
    pub category: String,
    /// Name within the category.
    pub name: String,
    /// Value, always a string.
    pub value: String,
}

/// A custom emoji.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Emoji {
    /// Emoji id; its image is `emoji/{id}/image`.
    pub id: String,
    /// Who added it.
    pub creator_id: String,
    /// Shortcode name, without colons.
    pub name: String,
    /// Milliseconds since the epoch.
    pub update_at: i64,
    /// Milliseconds since the epoch; nonzero when deleted.
    pub delete_at: i64,
}

/// A user's presence.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Status {
    /// User id.
    pub user_id: String,
    /// `online`, `away`, `dnd` or `offline`.
    pub status: String,
    /// Whether the user set it themselves.
    pub manual: bool,
    /// Milliseconds since the epoch.
    pub last_activity_at: i64,
    /// Seconds since the epoch when Do Not Disturb ends; 0 for no end.
    pub dnd_end_time: i64,
}

/// Counts shown in the channel header, from `channels/{id}/stats`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ChannelStats {
    /// Channel id.
    pub channel_id: String,
    /// Members.
    pub member_count: i64,
    /// Guests.
    pub guest_count: i64,
    /// Pinned posts.
    pub pinnedpost_count: i64,
    /// Files.
    pub files_count: i64,
    /// How many time zones its members are in, from
    /// `channels/{id}/timezones`; 0 when not asked (small channels) or
    /// unknown.
    #[serde(skip)]
    pub timezone_count: usize,
}

/// `users/autocomplete`: users matching a typed name.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct UserAutocomplete {
    /// Matches: in the channel when one was given, otherwise in the team (or
    /// anywhere).
    #[serde(deserialize_with = "null_as_default")]
    pub users: Vec<User>,
    /// Matches in the team but not the channel; only when a channel was given.
    #[serde(deserialize_with = "null_as_default")]
    pub out_of_channel: Vec<User>,
}

mod apps;
mod bookmarks;
mod calls;
mod commands;
mod dialogs;
mod names;
mod posts;
pub use apps::*;
pub use bookmarks::*;
pub use calls::*;
pub use commands::*;
pub use dialogs::*;
pub use names::*;
pub use posts::*;

/// Decodes `null` as the type's default, for lists and maps the server sends
/// as `null` when empty.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_switched_back_from_sso_signs_in_with_a_password() {
        let user = |service: &str| User {
            auth_service: service.into(),
            ..User::default()
        };
        assert!(user("").signs_in_with_password());
        assert!(user("email").signs_in_with_password());
        assert!(!user("gitlab").signs_in_with_password());
        assert!(!user("ldap").signs_in_with_password());
    }

    #[test]
    fn profile_attributes_follow_the_fields_order_and_visibility() {
        let fields: Vec<ProfileField> = serde_json::from_value(serde_json::json!([
            {"id": "team", "name": "Team", "type": "select", "attrs": {
                "sort_order": 2, "options": [{"id": "o1", "name": "Platform"}]}},
            {"id": "phone", "name": "phone", "type": "text", "attrs": {
                "sort_order": 1, "value_type": "phone", "display_name": "Phone"}},
            {"id": "skills", "name": "Skills", "type": "multiselect", "attrs": {
                "sort_order": 3, "options": [{"id": "a", "name": "Rust"}, {"id": "b", "name": "Go"}]}},
            {"id": "desk", "name": "Desk", "type": "text", "attrs": {"visibility": "always"}},
            {"id": "secret", "name": "Secret", "type": "text", "attrs": {"visibility": "hidden"}},
            {"id": "sync", "name": "Synced", "type": "text", "attrs": {"access_mode": "source_only"}},
            {"id": "unset", "name": "Unset", "type": "text", "attrs": null},
            {"id": "gone", "name": "Gone", "type": "text", "delete_at": 5}
        ]))
        .unwrap();
        let values = serde_json::from_value(serde_json::json!({
            "team": "o1", "phone": " +1 555 0100 ", "skills": ["b", "a", "zz"],
            "secret": "x", "sync": "y", "gone": "z"
        }))
        .unwrap();
        let shown: Vec<(String, String, ProfileValueKind)> = profile_attributes(&fields, &values)
            .into_iter()
            .map(|attribute| (attribute.label, attribute.value, attribute.kind))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("Desk".into(), String::new(), ProfileValueKind::Text),
                (
                    "Phone".into(),
                    "+1 555 0100".into(),
                    ProfileValueKind::Phone
                ),
                ("Team".into(), "Platform".into(), ProfileValueKind::Text),
                ("Skills".into(), "Go, Rust".into(), ProfileValueKind::Text),
            ]
        );
    }
}
