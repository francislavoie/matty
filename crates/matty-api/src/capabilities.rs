//! What a server can do, from `config/client` and `license/client`
//! (`format=old`, where every value is a string). Matty feature-gates on this
//! at connect time (PLAN §6.3).

use std::{collections::HashMap, fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// A Mattermost server version, `major.minor.patch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// Major version.
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Patch version.
    pub patch: u32,
}

impl Version {
    /// Builds a version from its parts.
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl FromStr for Version {
    type Err = String;

    /// Accepts `10.5.0`, `10.5` and dev builds such as `10.5.0-rc1` or
    /// `10.5.0.12345.abc`, reading the first three numbers.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts = text
            .trim()
            .trim_start_matches('v')
            .split(['.', '-', '+'])
            .map(|part| part.parse::<u32>());
        let mut next = |required: bool| match parts.next() {
            Some(Ok(number)) => Ok(number),
            None | Some(Err(_)) if !required => Ok(0),
            _ => Err(format!("`{text}` is not a version")),
        };
        Ok(Self::new(next(true)?, next(true)?, next(false)?))
    }
}

/// The oldest server Matty supports.
///
/// `POST /users/login/desktop_token`, which SSO needs, arrived in 9.1.0
/// (spike S3, `docs/spikes/S3.md`). PLAN §6.3 supports only recent
/// extended-support releases, so the floor is 9.5.0, the first of them with
/// the desktop-token flow.
pub const MINIMUM_VERSION: Version = Version::new(9, 5, 0);

/// How Collapsed Reply Threads is configured on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollapsedThreads {
    /// Turned off; threads are always expanded.
    Disabled,
    /// Available, off unless a user turns it on.
    DefaultOff,
    /// Available, on unless a user turns it off.
    DefaultOn,
    /// Always on.
    AlwaysOn,
}

impl CollapsedThreads {
    /// Whether a user can have threads collapsed at all.
    pub fn available(self) -> bool {
        self != Self::Disabled
    }
}

/// SSO providers the server has turned on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SsoProviders {
    /// GitLab.
    pub gitlab: bool,
    /// Google.
    pub google: bool,
    /// Office 365 (Entra ID).
    pub office365: bool,
    /// OpenID Connect.
    pub openid: bool,
    /// SAML 2.0.
    pub saml: bool,
    /// What the admin named the GitLab button (`GitLabButtonText`).
    pub gitlab_name: Option<String>,
    /// What the admin named the OpenID Connect button (`OpenIdButtonText`).
    pub openid_name: Option<String>,
    /// What the admin named the SAML button (`SamlLoginButtonText`).
    pub saml_name: Option<String>,
}

/// The server version is older than Matty supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("This server runs Mattermost {found}; Matty needs {minimum} or later.")]
pub struct UnsupportedVersion {
    /// The server's version.
    pub found: Version,
    /// The oldest version Matty supports.
    pub minimum: Version,
}

/// The feature gates Matty reads from a server.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerCapabilities {
    /// The gates the app keeps as they are.
    pub gates: Gates,
    /// Server version.
    pub version: Version,
    /// Server build number.
    pub build_number: Option<String>,
    /// When the server was built, as it words it.
    pub build_date: Option<String>,
    /// The commit the server was built from.
    pub build_hash: Option<String>,
    /// An Enterprise Edition build, licensed or not.
    pub enterprise_ready: bool,
    /// The site name the admin set.
    pub site_name: Option<String>,
    /// The address the admin set (`SiteURL`), which the server's own links
    /// use. People may reach the server at another one too.
    pub site_url: Option<String>,
    /// AD/LDAP sign-in is on.
    pub ldap: bool,
    /// Sign-in with an email address is allowed.
    pub email_login: bool,
    /// Sign-in with a username is allowed.
    pub username_login: bool,
    /// The sign-in form links to a password reset: `None` when the admin
    /// turned the link off, `Some("")` for the server's own page, or the
    /// admin's own address.
    pub forgot_password: Option<String>,
    /// Anyone may create an account here without an invite, so the sign-in
    /// form offers "Create an account".
    pub open_sign_up: bool,
    /// Enabled SSO providers.
    pub sso: SsoProviders,
    /// Collapsed Reply Threads mode.
    pub collapsed_threads: CollapsedThreads,
    /// Custom emoji are on.
    pub custom_emoji: bool,
    /// Link previews are on.
    pub link_previews: bool,
    /// Join and leave messages show for an account that never chose
    /// (`EnableJoinLeaveMessageByDefault`; on when the server is silent).
    pub join_leave_default: bool,
    /// Drafts sync through the server.
    pub synced_drafts: bool,
    /// Messages can be scheduled (`ScheduledPosts`, licensed servers).
    pub scheduled_posts: bool,
    /// The longest message the server accepts, in characters.
    pub max_post_size: usize,
    /// Direct and group messages may include people from other servers
    /// through Shared Channels (the `EnableSharedChannelsDMs` feature flag).
    pub shared_channel_dms: bool,
    /// Profile fields an AD/LDAP or SAML sign-in keeps in sync, which
    /// people can't change themselves.
    pub synced_profile: SyncedProfile,
    /// The team everyone on the server is in (`ExperimentalPrimaryTeam`,
    /// its URL name): nobody may leave it or join another team.
    pub primary_team: Option<String>,
    /// The composer's emoji picker has a GIFs tab (`EnableGifPicker`): the
    /// server's `GiphySdkKey`, which GIPHY wants with each search. `None`
    /// when the picker is off or the key is missing.
    pub giphy_key: Option<String>,
    /// The system console's announcement banner (`EnableBanner` with a
    /// `BannerText`), shown across the top of every window.
    pub announcement: Option<Announcement>,
    /// How long after posting a message can still be edited, in seconds
    /// (`PostEditTimeLimit`); `None` when there is no limit (-1).
    pub post_edit_time_limit: Option<u64>,
    /// Messages can carry files (`EnableFileAttachments`).
    pub file_attachments: bool,
    /// What the admin asks of apps on phones.
    pub phone_rules: PhoneRules,
    /// Users can set a custom status (`EnableCustomUserStatuses`).
    pub custom_statuses: bool,
    /// How people's names show for an account that never chose
    /// (`TeammateNameDisplay`): `username`, `nickname_full_name` or
    /// `full_name`.
    pub teammate_name_display: Option<String>,
    /// The emoji picker is on (`EnableEmojiPicker`).
    pub emoji_picker: bool,
    /// Archived channels can be browsed and read
    /// (`ExperimentalViewArchivedChannels`).
    pub view_archived_channels: bool,
    /// Typing notices go out (`EnableUserTypingMessages`).
    pub typing: bool,
    /// The server tracks who is online (`EnableUserStatuses`, on unless
    /// sent as false): when off, the web app asks for no statuses.
    pub user_statuses: bool,
    /// The shortest gap between typing notices for one place
    /// (`TimeBetweenUserTypingUpdatesMilliseconds`), when set.
    pub typing_interval_ms: Option<u64>,
    /// Channels with this many members or more get no typing notices, as
    /// in the web app (`MaxNotificationsPerChannel`), when set.
    pub max_notifications_per_channel: Option<u64>,
    /// Help pages the admin pointed at their own (#1105).
    pub help_links: HelpLinks,
    /// The largest upload the server accepts, in bytes.
    pub max_file_size: u64,
    /// Whether images go through the server's image proxy.
    pub image_proxy: bool,
    /// Channel bookmarks are on (#226): the `ChannelBookmarks` feature flag
    /// where the server still has it (9.x), and every server from 10.0 on,
    /// which dropped the flag once bookmarks shipped. They need a license
    /// too: without one the server answers every bookmark call with 501
    /// `api.channel.bookmark.channel_bookmark.license.error` (recorded
    /// from 10.5, whose config still reports the flag on).
    pub channel_bookmarks: bool,
    /// Channel banners show: they need Enterprise Advanced (or Entry,
    /// which includes it).
    pub channel_banners: bool,
    /// Custom terms of service everyone must accept (a licensed feature),
    /// with how many days an acceptance lasts; 0 is for ever.
    pub custom_terms: Option<u64>,
    /// Move Thread (the server's "Wrangler"): on behind the
    /// `MoveThreadsEnabled` feature flag, and only with a license.
    pub move_threads: Option<MoveThreads>,
    /// Profiles show the custom attributes an admin defined (an
    /// Enterprise license, as the official client decides).
    pub profile_attributes: bool,
    /// People may report messages for review (content flagging: the
    /// `ContentFlagging` feature flag and an Enterprise Advanced license);
    /// each team turns it on or off.
    pub content_flagging: bool,
    /// The admin turned guest tags off (`HideGuestTags`): guests' names
    /// carry no GUEST tag.
    pub hide_guest_tags: bool,
    /// The sign-in page's custom branding (`EnableCustomBrand`): the
    /// brand image and text in place of the welcome, as the official
    /// client shows them.
    pub custom_brand: Option<CustomBrand>,
    /// The sign-in card's title in place of "Sign in"
    /// (`CustomDescriptionText`).
    pub sign_in_title: Option<String>,
    /// The server has a license.
    pub licensed: bool,
    /// The license tier, such as `professional` or `enterprise`.
    pub sku: Option<String>,
    /// Who the license is for, as About shows it.
    pub licensed_to: Option<String>,
}

/// The gates Matty's views read as the server set them. Every one is off by
/// default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gates {
    /// Message priority is on (`PostPriority`).
    pub labels: bool,
    /// Posts can ask for acknowledgements: message priority is on and the
    /// license is Professional or above (`PostAcknowledgements`).
    pub acks: bool,
    /// Urgent posts can repeat their notification until acknowledged:
    /// acknowledgements are on and `AllowPersistentNotifications`.
    pub persistent: bool,
    /// ... and guests may send them too
    /// (`AllowPersistentNotificationsForGuests`).
    pub persistent_guests: bool,
    /// How often a persistent notification repeats, in minutes.
    pub persistent_interval_minutes: u64,
    /// How many times a persistent notification repeats at most.
    pub persistent_max_count: u64,
    /// How many people one post may notify persistently
    /// (`PersistentNotificationMaxRecipients`, 5 by default).
    pub persistent_max_recipients: u64,
    /// Ask before @all, @channel or @here notifies a big channel
    /// (`EnableConfirmNotificationsToChannel`).
    pub confirm_channel_wide: bool,
    /// The server sends notification emails (`SendEmailNotifications`).
    pub email_notifications: bool,
    /// Notification emails can be batched (`EnableEmailBatching`), so the
    /// user may pick how often they come.
    pub email_batching: bool,
    /// A new email address counts only once its owner opened the link sent
    /// there (`RequireEmailVerification`).
    pub email_verification: bool,
    /// The server sends mobile push notifications (`SendPushNotifications`).
    pub push_notifications: bool,
    /// Users may set an out-of-office reply
    /// (`ExperimentalEnableAutomaticReplies`).
    pub automatic_replies: bool,
    /// Users may turn on multi-factor authentication
    /// (`EnableMultifactorAuthentication`).
    pub mfa: bool,
    /// Every user must keep it on (`EnforceMultifactorAuthentication`).
    pub mfa_required: bool,
    /// Users with the permission may make personal access tokens
    /// (`EnableUserAccessTokens`).
    pub access_tokens: bool,
    /// Profiles show when someone was last online, unless they turned
    /// sharing it off (`EnableLastActiveTime`).
    pub last_active: bool,
    /// Incoming webhooks can be made (`EnableIncomingWebhooks`, #1071).
    pub incoming_webhooks: bool,
    /// Outgoing webhooks can be made (`EnableOutgoingWebhooks`, #1073).
    pub outgoing_webhooks: bool,
    /// Custom slash commands can be made (`EnableCommands`, #1071).
    pub custom_commands: bool,
    /// Bot accounts can be made (`EnableBotAccountCreation`, #1075).
    pub bot_accounts: bool,
    /// OAuth 2.0 applications can be made (`EnableOAuthServiceProvider`).
    pub oauth_apps: bool,
    /// Outgoing OAuth connections can be made (`EnableOutgoingOAuthConnections`,
    /// which a server reports only with a license that has them).
    pub outgoing_oauth_connections: bool,
    /// Files can be shared by a public link (`EnablePublicLink`).
    pub public_links: bool,
    /// Users may deactivate their own account (`EnableUserDeactivation`).
    pub deactivation: bool,
    /// Users can't change how names show (`LockTeammateNameDisplay`, a
    /// licensed setting the server only reports on with a license).
    pub teammate_name_display_locked: bool,
    /// How many different emoji a post can carry
    /// (`UniqueEmojiReactionLimitPerPost`); `None` for no limit (0).
    pub reaction_limit: Option<u64>,
    /// People can be invited to a team by email (`EnableEmailInvitations`).
    pub email_invites: bool,
    /// What a new password must have.
    pub password_rules: PasswordRules,
    /// Direct messages stay within a team (`RestrictDirectMessage` =
    /// `team`); by default anyone on the server can message anyone.
    pub dms_within_team: bool,
    /// Burn-on-read messages are on (the `BurnOnRead` feature flag,
    /// `EnableBurnOnRead` and an Enterprise Advanced license): how long a
    /// revealed one lasts, in seconds.
    pub burn_on_read: Option<u32>,
    /// SVG files show as pictures (`EnableSVGs`); otherwise as files.
    pub svgs: bool,
    /// People may make their own user groups (`EnableCustomGroups`).
    pub custom_groups: bool,
    /// People can be invited as guests (`EnableGuestAccounts` with a
    /// license that has `GuestAccounts`).
    pub guest_invites: bool,
    /// Unread channels gather in an Unreads section for an account that
    /// never chose (`ExperimentalGroupUnreadChannels` is `default_on`).
    pub unread_section_default: bool,
}

impl std::ops::Deref for ServerCapabilities {
    type Target = Gates;

    fn deref(&self) -> &Gates {
        &self.gates
    }
}

/// The sign-in page's custom branding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomBrand {
    /// The text under the brand image (`CustomBrandText`, Markdown).
    pub text: Option<String>,
}

/// Who may move threads, and from where (`WranglerSettings`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoveThreads {
    /// System roles allowed to move threads; empty allows everyone. A
    /// system admin always may.
    pub permitted_roles: Vec<String>,
    /// Email domains a mover's address must end in; empty allows any.
    pub allowed_email_domains: Vec<String>,
    /// Threads may move out of private channels.
    pub from_private: bool,
    /// Threads may move out of direct messages.
    pub from_direct: bool,
    /// Threads may move out of group messages.
    pub from_group: bool,
}

impl MoveThreads {
    /// Whether a user with these system `roles` and `email` may move
    /// threads at all, as the server checks.
    pub fn permits(&self, roles: &str, email: &str) -> bool {
        let roles: Vec<&str> = roles.split_whitespace().collect();
        if roles.contains(&"system_admin") {
            return true;
        }
        let role_ok = self.permitted_roles.is_empty()
            || self
                .permitted_roles
                .iter()
                .any(|permitted| roles.contains(&permitted.as_str()));
        let email = email.to_ascii_lowercase();
        let domain_ok = self.allowed_email_domains.is_empty()
            || self.allowed_email_domains.iter().any(|domain| {
                let domain = domain.trim_start_matches('@').to_ascii_lowercase();
                email.ends_with(&format!("@{domain}"))
            });
        role_ok && domain_ok
    }
}

/// A comma-separated setting as its trimmed, non-empty parts.
fn list(map: &OldFormat, key: &str) -> Vec<String> {
    text(map, key)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The raw `format=old` payload: every value is a string.
pub type OldFormat = HashMap<String, serde_json::Value>;

/// What a new password must have (`PasswordMinimumLength`,
/// `PasswordRequireLowercase` and the rest of the console's Password
/// settings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordRules {
    /// The fewest characters.
    pub min_length: usize,
    /// At least one lowercase letter.
    pub lowercase: bool,
    /// At least one uppercase letter.
    pub uppercase: bool,
    /// At least one digit.
    pub number: bool,
    /// At least one symbol: ASCII punctuation or a space, as the server
    /// counts them.
    pub symbol: bool,
}

impl Default for PasswordRules {
    /// The server's defaults.
    fn default() -> Self {
        Self {
            min_length: 8,
            lowercase: false,
            uppercase: false,
            number: false,
            symbol: false,
        }
    }
}

impl PasswordRules {
    /// Whether `password` meets every rule.
    pub fn accepts(&self, password: &str) -> bool {
        let has = |test: fn(char) -> bool| password.chars().any(test);
        password.chars().count() >= self.min_length
            && (!self.lowercase || has(|c| c.is_lowercase()))
            && (!self.uppercase || has(|c| c.is_uppercase()))
            && (!self.number || has(|c| c.is_ascii_digit()))
            && (!self.symbol || has(|c| c.is_ascii_punctuation() || c == ' '))
    }
}

/// The announcement banner an admin set in the system console.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// Markdown, as the server stores it.
    pub text: String,
    /// The bar's color, as CSS (`BannerColor`).
    pub color: String,
    /// The text's color, as CSS (`BannerTextColor`).
    pub text_color: String,
    /// Whether people may close it (`AllowBannerDismissal`).
    pub dismissible: bool,
}

/// What the admin asks of apps on phones, in the system console's Mobile
/// Security. The server only sends what its license has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneRules {
    /// Face ID, a fingerprint or the phone's passcode opens the app
    /// (`MobileEnableBiometrics`).
    pub unlock: bool,
    /// Jailbroken and rooted phones stay out (`MobileJailbreakProtection`).
    pub trusted_only: bool,
    /// Screenshots and recordings show nothing (`MobilePreventScreenCapture`).
    pub hide_screen: bool,
    /// Files can be fetched to the phone (`EnableMobileFileDownload`).
    pub downloads: bool,
    /// Files can be sent from the phone (`EnableMobileFileUpload`).
    pub uploads: bool,
    /// Files are looked at in the app and never leave it
    /// (`MobileEnableSecureFilePreview`).
    pub view_only: bool,
    /// Who is signed in is written across the screen
    /// (`ExperimentalEnableWatermark`).
    pub watermark: bool,
}

impl PhoneRules {
    fn of(config: &OldFormat) -> Self {
        Self {
            unlock: flag(config, "MobileEnableBiometrics"),
            trusted_only: flag(config, "MobileJailbreakProtection"),
            hide_screen: flag(config, "MobilePreventScreenCapture"),
            downloads: !off(config, "EnableMobileFileDownload"),
            uploads: !off(config, "EnableMobileFileUpload"),
            view_only: flag(config, "MobileEnableSecureFilePreview"),
            watermark: flag(config, "ExperimentalEnableWatermark"),
        }
    }
}

/// The help pages a server links to: `HelpLink`, `ReportAProblemLink`,
/// `TermsOfServiceLink` and `PrivacyPolicyLink`. Each is kept only where
/// the admin changed it: Mattermost's defaults lead to mattermost.com's
/// pages about its own apps, not to anyone who can help with Matty or
/// this server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelpLinks {
    /// Help resources.
    pub help: Option<String>,
    /// Where to report a problem.
    pub report_problem: Option<String>,
    /// Terms of use.
    pub terms: Option<String>,
    /// Privacy policy.
    pub privacy: Option<String>,
}

impl HelpLinks {
    fn of(config: &OldFormat) -> Self {
        let custom = |key: &str| {
            text(config, key)
                .map(str::trim)
                .filter(|link| !link.is_empty() && !link.starts_with("https://mattermost.com/"))
                .map(str::to_owned)
        };
        Self {
            help: custom("HelpLink"),
            report_problem: custom("ReportAProblemLink"),
            terms: custom("TermsOfServiceLink"),
            privacy: custom("PrivacyPolicyLink"),
        }
    }

    /// Whether any link is set.
    pub fn any(&self) -> bool {
        self.help.is_some()
            || self.report_problem.is_some()
            || self.terms.is_some()
            || self.privacy.is_some()
    }
}

/// Profile fields the sign-in service keeps in sync (`Ldap…AttributeSet`
/// and `Saml…AttributeSet`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncedProfile {
    /// For people who sign in with AD/LDAP.
    pub ldap: SyncedFields,
    /// For people who sign in with SAML.
    pub saml: SyncedFields,
}

/// Which profile fields one sign-in service sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncedFields {
    /// First name.
    pub first_name: bool,
    /// Last name.
    pub last_name: bool,
    /// Nickname.
    pub nickname: bool,
    /// Position.
    pub position: bool,
    /// Profile picture (AD/LDAP only).
    pub picture: bool,
}

impl SyncedProfile {
    fn of(config: &OldFormat) -> Self {
        let fields = |prefix: &str| SyncedFields {
            first_name: flag(config, &format!("{prefix}FirstNameAttributeSet")),
            last_name: flag(config, &format!("{prefix}LastNameAttributeSet")),
            nickname: flag(config, &format!("{prefix}NicknameAttributeSet")),
            position: flag(config, &format!("{prefix}PositionAttributeSet")),
            picture: flag(config, &format!("{prefix}PictureAttributeSet")),
        };
        Self {
            ldap: fields("Ldap"),
            saml: fields("Saml"),
        }
    }

    /// What `auth_service` sets, as the web app's General settings read
    /// it: a name from GitLab, Google, Entra ID or OpenID is always theirs.
    pub fn locks(&self, auth_service: &str) -> ProfileLocks {
        let synced = match auth_service {
            "ldap" => self.ldap,
            "saml" => self.saml,
            _ => SyncedFields::default(),
        };
        let oauth = matches!(auth_service, "gitlab" | "google" | "office365" | "openid");
        ProfileLocks {
            name: oauth || synced.first_name || synced.last_name,
            nickname: synced.nickname,
            position: synced.position,
            username: !auth_service.is_empty(),
            picture: synced.picture,
        }
    }
}

/// The sign-in service as Mattermost names it to people.
pub fn service_name(service: &str) -> String {
    match service {
        "gitlab" => "GitLab".into(),
        "google" => "Google".into(),
        "office365" => "Entra ID".into(),
        "ldap" => "AD/LDAP".into(),
        "saml" => "SAML".into(),
        "openid" => "OpenID Connect".into(),
        other => other.to_string(),
    }
}

/// Profile fields a person can't change in Mattermost because their
/// sign-in service owns them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfileLocks {
    /// First and last name.
    pub name: bool,
    /// Nickname.
    pub nickname: bool,
    /// Position.
    pub position: bool,
    /// Username: any sign-in other than email and password.
    pub username: bool,
    /// Profile picture.
    pub picture: bool,
}

fn text<'a>(map: &'a OldFormat, key: &str) -> Option<&'a str> {
    map.get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
}

/// A setting's text when the admin set one.
fn named(map: &OldFormat, key: &str) -> Option<String> {
    text(map, key)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

fn flag(map: &OldFormat, key: &str) -> bool {
    match map.get(key) {
        Some(serde_json::Value::String(value)) => value.eq_ignore_ascii_case("true"),
        Some(serde_json::Value::Bool(value)) => *value,
        _ => false,
    }
}

/// True only when the server sends `key` as false, so a setting an older
/// server does not send stays on.
fn off(map: &OldFormat, key: &str) -> bool {
    match map.get(key) {
        Some(serde_json::Value::String(value)) => value.eq_ignore_ascii_case("false"),
        Some(serde_json::Value::Bool(value)) => !*value,
        _ => false,
    }
}

fn number(map: &OldFormat, key: &str) -> Option<u64> {
    match map.get(key)? {
        serde_json::Value::String(value) => value.trim().parse().ok(),
        serde_json::Value::Number(value) => value.as_u64(),
        _ => None,
    }
}

/// Mattermost's default `MaxPostSize` when the server does not send one.
const DEFAULT_MAX_POST_SIZE: usize = 16_383;
/// Mattermost's default `PersistentNotificationIntervalMinutes`.
const DEFAULT_PERSISTENT_INTERVAL: u64 = 5;
/// Mattermost's default `PersistentNotificationMaxCount`.
const DEFAULT_PERSISTENT_COUNT: u64 = 6;
/// Mattermost's default `MaxFileSize` (100 MB).
const DEFAULT_MAX_FILE_SIZE: u64 = 104_857_600;

impl ServerCapabilities {
    /// Reads the client config and license, both requested with `format=old`.
    pub fn from_old_format(config: &OldFormat, license: &OldFormat) -> Result<Self, String> {
        let version = text(config, "Version")
            .ok_or("the server did not report its version")?
            .parse::<Version>()?;
        let licensed = flag(license, "IsLicensed");
        let collapsed_threads = match text(config, "CollapsedThreads") {
            Some("default_off") => CollapsedThreads::DefaultOff,
            Some("default_on") => CollapsedThreads::DefaultOn,
            Some("always_on") => CollapsedThreads::AlwaysOn,
            _ => CollapsedThreads::Disabled,
        };
        let sku = licensed
            .then(|| text(license, "SkuShortName").map(str::to_string))
            .flatten();
        let advanced = matches!(sku.as_deref(), Some("advanced" | "entry"));
        let labels = flag(config, "PostPriority");
        // Acknowledgements and persistent notifications need Professional
        // or above; the server only sends their settings then.
        let paid = licensed && sku.as_deref() != Some("starter");
        let acks = labels && (flag(config, "PostAcknowledgements") || paid);
        let gates = Gates {
            labels,
            acks,
            persistent: acks && paid && flag(config, "AllowPersistentNotifications"),
            persistent_guests: acks
                && paid
                && flag(config, "AllowPersistentNotifications")
                && flag(config, "AllowPersistentNotificationsForGuests"),
            persistent_interval_minutes: number(config, "PersistentNotificationIntervalMinutes")
                .filter(|minutes| *minutes > 0)
                .unwrap_or(DEFAULT_PERSISTENT_INTERVAL),
            persistent_max_count: number(config, "PersistentNotificationMaxCount")
                .filter(|count| *count > 0)
                .unwrap_or(DEFAULT_PERSISTENT_COUNT),
            persistent_max_recipients: number(config, "PersistentNotificationMaxRecipients")
                .filter(|count| *count > 0)
                .unwrap_or(5),
            confirm_channel_wide: flag(config, "EnableConfirmNotificationsToChannel"),
            email_notifications: flag(config, "SendEmailNotifications"),
            email_batching: flag(config, "EnableEmailBatching"),
            email_verification: flag(config, "RequireEmailVerification"),
            push_notifications: flag(config, "SendPushNotifications"),
            automatic_replies: flag(config, "ExperimentalEnableAutomaticReplies"),
            mfa: flag(config, "EnableMultifactorAuthentication"),
            mfa_required: flag(config, "EnforceMultifactorAuthentication"),
            access_tokens: flag(config, "EnableUserAccessTokens"),
            last_active: flag(config, "EnableLastActiveTime"),
            incoming_webhooks: flag(config, "EnableIncomingWebhooks"),
            outgoing_webhooks: flag(config, "EnableOutgoingWebhooks"),
            custom_commands: flag(config, "EnableCommands"),
            bot_accounts: flag(config, "EnableBotAccountCreation"),
            oauth_apps: flag(config, "EnableOAuthServiceProvider"),
            outgoing_oauth_connections: licensed && flag(config, "EnableOutgoingOAuthConnections"),
            public_links: flag(config, "EnablePublicLink"),
            deactivation: flag(config, "EnableUserDeactivation"),
            teammate_name_display_locked: flag(config, "LockTeammateNameDisplay"),
            reaction_limit: number(config, "UniqueEmojiReactionLimitPerPost")
                .filter(|limit| *limit > 0),
            email_invites: flag(config, "EnableEmailInvitations"),
            password_rules: PasswordRules {
                min_length: number(config, "PasswordMinimumLength")
                    .map_or(PasswordRules::default().min_length, |min| min as usize),
                lowercase: flag(config, "PasswordRequireLowercase"),
                uppercase: flag(config, "PasswordRequireUppercase"),
                number: flag(config, "PasswordRequireNumber"),
                symbol: flag(config, "PasswordRequireSymbol"),
            },
            dms_within_team: text(config, "RestrictDirectMessage") == Some("team"),
            burn_on_read: (licensed
                && flag(config, "FeatureFlagBurnOnRead")
                && flag(config, "EnableBurnOnRead")
                && advanced)
                .then(|| {
                    text(config, "BurnOnReadDurationSeconds")
                        .and_then(|seconds| seconds.parse().ok())
                        .unwrap_or(600)
                }),
            svgs: flag(config, "EnableSVGs"),
            custom_groups: flag(config, "EnableCustomGroups"),
            guest_invites: licensed
                && flag(license, "GuestAccounts")
                && flag(config, "EnableGuestAccounts"),
            unread_section_default: text(config, "ExperimentalGroupUnreadChannels")
                == Some("default_on"),
        };
        Ok(Self {
            gates,
            version,
            build_number: text(config, "BuildNumber").map(str::to_string),
            build_date: text(config, "BuildDate").map(str::to_string),
            build_hash: text(config, "BuildHash").map(str::to_string),
            enterprise_ready: flag(config, "BuildEnterpriseReady"),
            site_name: text(config, "SiteName").map(str::to_string),
            site_url: named(config, "SiteURL"),
            ldap: flag(config, "EnableLdap"),
            email_login: flag(config, "EnableSignInWithEmail"),
            username_login: flag(config, "EnableSignInWithUsername"),
            // On unless the admin turned it off, as in the webapp.
            forgot_password: (!off(config, "PasswordEnableForgotLink")).then(|| {
                text(config, "ForgotPasswordLink")
                    .unwrap_or_default()
                    .to_string()
            }),
            // As the webapp: an open server with account creation on and
            // some way to sign up.
            open_sign_up: flag(config, "EnableOpenServer")
                && !off(config, "EnableUserCreation")
                && [
                    "EnableSignUpWithEmail",
                    "EnableSignUpWithGitLab",
                    "EnableSignUpWithGoogle",
                    "EnableSignUpWithOffice365",
                    "EnableSignUpWithOpenId",
                    "EnableLdap",
                    "EnableSaml",
                ]
                .iter()
                .any(|key| flag(config, key)),
            sso: SsoProviders {
                gitlab: flag(config, "EnableSignUpWithGitLab"),
                google: flag(config, "EnableSignUpWithGoogle"),
                office365: flag(config, "EnableSignUpWithOffice365"),
                openid: flag(config, "EnableSignUpWithOpenId"),
                saml: flag(config, "EnableSaml"),
                gitlab_name: named(config, "GitLabButtonText"),
                openid_name: named(config, "OpenIdButtonText"),
                saml_name: named(config, "SamlLoginButtonText"),
            },
            collapsed_threads,
            custom_emoji: flag(config, "EnableCustomEmoji"),
            link_previews: flag(config, "EnableLinkPreviews"),
            join_leave_default: text(config, "EnableJoinLeaveMessageByDefault") != Some("false"),
            synced_drafts: flag(config, "AllowSyncedDrafts"),
            scheduled_posts: licensed && flag(config, "ScheduledPosts"),
            shared_channel_dms: flag(config, "FeatureFlagEnableSharedChannelsDMs"),
            primary_team: named(config, "ExperimentalPrimaryTeam"),
            synced_profile: SyncedProfile::of(config),
            max_post_size: number(config, "MaxPostSize")
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(DEFAULT_MAX_POST_SIZE),
            giphy_key: flag(config, "EnableGifPicker")
                .then(|| text(config, "GiphySdkKey").map(str::to_string))
                .flatten(),
            announcement: flag(config, "EnableBanner")
                .then(|| text(config, "BannerText"))
                .flatten()
                .map(|banner| Announcement {
                    text: banner.trim().to_string(),
                    color: text(config, "BannerColor").unwrap_or("#f2a93b").to_string(),
                    text_color: text(config, "BannerTextColor")
                        .unwrap_or("#333333")
                        .to_string(),
                    dismissible: flag(config, "AllowBannerDismissal"),
                })
                .filter(|banner| !banner.text.is_empty()),
            post_edit_time_limit: number(config, "PostEditTimeLimit").filter(|secs| *secs > 0),
            // Servers before these settings allowed both.
            file_attachments: !off(config, "EnableFileAttachments"),
            phone_rules: PhoneRules::of(config),
            custom_statuses: !off(config, "EnableCustomUserStatuses"),
            teammate_name_display: text(config, "TeammateNameDisplay").map(str::to_owned),
            emoji_picker: !off(config, "EnableEmojiPicker"),
            view_archived_channels: !off(config, "ExperimentalViewArchivedChannels"),
            typing: !off(config, "EnableUserTypingMessages"),
            user_statuses: !off(config, "EnableUserStatuses"),
            typing_interval_ms: number(config, "TimeBetweenUserTypingUpdatesMilliseconds")
                .filter(|ms| *ms > 0),
            max_notifications_per_channel: number(config, "MaxNotificationsPerChannel")
                .filter(|max| *max > 0),
            help_links: HelpLinks::of(config),
            max_file_size: number(config, "MaxFileSize").unwrap_or(DEFAULT_MAX_FILE_SIZE),
            image_proxy: flag(config, "HasImageProxy"),
            channel_bookmarks: licensed
                && match config.get("FeatureFlagChannelBookmarks") {
                    Some(_) => flag(config, "FeatureFlagChannelBookmarks"),
                    None => version >= Version::new(10, 0, 0),
                },
            channel_banners: licensed && advanced,
            custom_brand: flag(config, "EnableCustomBrand").then(|| CustomBrand {
                text: named(config, "CustomBrandText"),
            }),
            sign_in_title: named(config, "CustomDescriptionText"),
            hide_guest_tags: flag(config, "HideGuestTags"),
            content_flagging: licensed && flag(config, "FeatureFlagContentFlagging") && advanced,
            profile_attributes: licensed
                && matches!(
                    sku.as_deref(),
                    Some("enterprise" | "E20" | "advanced" | "entry")
                ),
            custom_terms: (licensed
                && flag(license, "CustomTermsOfService")
                && flag(config, "EnableCustomTermsOfService"))
            .then(|| number(config, "CustomTermsOfServiceReAcceptancePeriod").unwrap_or(0)),
            move_threads: (licensed && flag(config, "FeatureFlagMoveThreadsEnabled")).then(|| {
                MoveThreads {
                    permitted_roles: list(config, "WranglerPermittedWranglerRoles"),
                    allowed_email_domains: list(config, "WranglerAllowedEmailDomain"),
                    from_private: flag(config, "WranglerMoveThreadFromPrivateChannelEnable"),
                    from_direct: flag(config, "WranglerMoveThreadFromDirectMessageChannelEnable"),
                    from_group: flag(config, "WranglerMoveThreadFromGroupMessageChannelEnable"),
                }
            }),
            licensed,
            licensed_to: licensed
                .then(|| text(license, "Company").map(str::to_string))
                .flatten(),
            sku,
        })
    }

    /// Fails when the server is older than [`MINIMUM_VERSION`].
    pub fn minimum_supported(&self) -> Result<(), UnsupportedVersion> {
        if self.version < MINIMUM_VERSION {
            Err(UnsupportedVersion {
                found: self.version,
                minimum: MINIMUM_VERSION,
            })
        } else {
            Ok(())
        }
    }
}

/// The `system/ping` answer.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Ping {
    /// `OK` when healthy.
    pub status: String,
}

impl Ping {
    /// Whether the server reported itself healthy.
    pub fn is_ok(&self) -> bool {
        self.status.eq_ignore_ascii_case("ok")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str) -> OldFormat {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
    }

    fn team() -> ServerCapabilities {
        ServerCapabilities::from_old_format(
            &load("config_client_team.json"),
            &load("license_client_unlicensed.json"),
        )
        .unwrap()
    }

    /// The Team Edition fixture with `pairs` laid over its config.
    fn team_with(pairs: &[(&str, &str)]) -> ServerCapabilities {
        let mut config = load("config_client_team.json");
        config.extend(map(pairs));
        ServerCapabilities::from_old_format(&config, &load("license_client_unlicensed.json"))
            .unwrap()
    }

    /// A 10.5 server that sends only `config` and `license`.
    fn caps(config: &[(&str, &str)], license: &[(&str, &str)]) -> ServerCapabilities {
        let mut config = map(config);
        config.insert("Version".into(), "10.5.0".into());
        ServerCapabilities::from_old_format(&config, &map(license)).unwrap()
    }

    fn map(pairs: &[(&str, &str)]) -> OldFormat {
        let pairs = pairs.iter();
        pairs.map(|(k, v)| ((*k).into(), (*v).into())).collect()
    }

    fn enterprise() -> ServerCapabilities {
        ServerCapabilities::from_old_format(
            &load("config_client_enterprise.json"),
            &load("license_client_enterprise.json"),
        )
        .unwrap()
    }

    #[test]
    fn sign_in_services_read_as_people_know_them() {
        assert_eq!(service_name("gitlab"), "GitLab");
        assert_eq!(service_name("ldap"), "AD/LDAP");
        assert_eq!(service_name("office365"), "Entra ID");
        assert_eq!(service_name("keycloak"), "keycloak");
    }

    #[test]
    fn shared_channel_dms_follow_the_feature_flag() {
        // As the recorded configs name it.
        let flag = "FeatureFlagEnableSharedChannelsDMs";
        assert_eq!(load("v11.7/config_client.json")[flag], "false");
        assert!(team_with(&[(flag, "true")]).shared_channel_dms);
        assert!(!team_with(&[(flag, "false")]).shared_channel_dms);
    }

    #[test]
    fn profile_attributes_need_an_enterprise_license() {
        let attributes = |sku: &str| {
            caps(&[], &[("IsLicensed", "true"), ("SkuShortName", sku)]).profile_attributes
        };
        assert!(attributes("enterprise") && attributes("E20") && attributes("advanced"));
        assert!(!attributes("professional") && !team().profile_attributes);
    }

    #[test]
    fn reporting_messages_needs_the_flag_and_enterprise_advanced() {
        let read = |sku: &str, flag: &str| {
            let license = [("IsLicensed", "true"), ("SkuShortName", sku)];
            caps(&[("FeatureFlagContentFlagging", flag)], &license).content_flagging
        };
        assert!(read("advanced", "true") && read("entry", "true"));
        assert!(!read("advanced", "false") && !read("enterprise", "true"));
        assert!(!team().content_flagging);
    }

    #[test]
    fn burn_on_read_needs_the_flag_the_setting_and_enterprise_advanced() {
        let read = |sku: &str, enabled: &str| {
            let config = [
                ("FeatureFlagBurnOnRead", "true"),
                ("EnableBurnOnRead", enabled),
                ("BurnOnReadDurationSeconds", "300"),
            ];
            caps(&config, &[("IsLicensed", "true"), ("SkuShortName", sku)]).burn_on_read
        };
        assert_eq!(read("advanced", "true"), Some(300));
        assert_eq!(read("advanced", "false"), None);
        assert_eq!(read("professional", "true"), None);
        assert_eq!(team().burn_on_read, None);
    }

    #[test]
    fn channel_banners_need_enterprise_advanced() {
        let read =
            |sku: &str| caps(&[], &[("IsLicensed", "true"), ("SkuShortName", sku)]).channel_banners;
        assert!(read("advanced") && read("entry"));
        assert!(!read("enterprise") && !read("professional"));
        assert!(!team().channel_banners);
        let banner = |enabled: bool, text: &str, color: &str| crate::models::ChannelBanner {
            enabled,
            text: text.into(),
            background_color: color.into(),
        };
        assert_eq!(
            banner(true, "Internal only", "#dd4b39").shown(),
            Some(("Internal only", "#dd4b39"))
        );
        assert_eq!(banner(false, "Internal only", "#dd4b39").shown(), None);
        assert_eq!(banner(true, " ", "#dd4b39").shown(), None);
        assert_eq!(banner(true, "Internal only", "").shown(), None);
    }

    #[test]
    fn custom_terms_need_the_license_feature_and_the_setting() {
        let read = |feature: &str, enabled: &str| {
            let config = [
                ("EnableCustomTermsOfService", enabled),
                ("CustomTermsOfServiceReAcceptancePeriod", "365"),
            ];
            let license = [("IsLicensed", "true"), ("CustomTermsOfService", feature)];
            caps(&config, &license).custom_terms
        };
        assert_eq!(read("true", "true"), Some(365));
        assert_eq!(read("false", "true"), None);
        assert_eq!(read("true", "false"), None);
        assert_eq!(team().custom_terms, None);
    }

    #[test]
    fn guest_invites_need_the_license_feature_and_the_setting() {
        let read = |licensed: &str, feature: &str, enabled: &str| {
            let license = [("IsLicensed", licensed), ("GuestAccounts", feature)];
            caps(&[("EnableGuestAccounts", enabled)], &license).guest_invites
        };
        assert!(read("true", "true", "true"));
        assert!(!read("true", "true", "false"));
        assert!(!read("true", "false", "true"));
        assert!(!read("false", "true", "true"));
        assert!(!team().guest_invites);
    }

    #[test]
    fn move_thread_needs_the_flag_and_a_license_and_follows_the_settings() {
        let read = |licensed: &str, pairs: &[(&str, &str)]| {
            caps(pairs, &[("IsLicensed", licensed)]).move_threads
        };
        let on = [
            ("FeatureFlagMoveThreadsEnabled", "true"),
            (
                "WranglerPermittedWranglerRoles",
                "system_user_manager, system_user",
            ),
            ("WranglerAllowedEmailDomain", "example.com"),
            ("WranglerMoveThreadFromPrivateChannelEnable", "true"),
        ];
        assert_eq!(read("false", &on), None);
        assert_eq!(read("true", &on[1..]), None);
        let moves = read("true", &on).unwrap();
        assert_eq!(
            moves.permitted_roles,
            ["system_user_manager", "system_user"]
        );
        assert!(moves.from_private && !moves.from_direct);
        assert!(moves.permits("system_user", "ada@example.com"));
        assert!(!moves.permits("system_user", "ada@elsewhere.test"));
        assert!(!moves.permits("system_guest", "ada@example.com"));
        assert!(moves.permits("system_user system_admin", "root@elsewhere.test"));
        assert!(MoveThreads::default().permits("system_guest", ""));
    }

    #[test]
    fn the_build_is_read_for_about() {
        let team = team();
        assert_eq!(team.build_number.as_deref(), Some("13456"));
        assert_eq!(
            team.build_date.as_deref(),
            Some("Mon Oct 13 12:00:00 UTC 2026")
        );
        assert_eq!(team.build_hash.as_deref(), Some("0123456789abcdef"));
        assert!(!team.enterprise_ready);
        assert!(enterprise().enterprise_ready);
    }

    #[test]
    fn the_forgot_password_link_follows_the_admin() {
        let with = |pairs: &[(&str, &str)]| caps(pairs, &[]).forgot_password;
        assert_eq!(with(&[]), Some(String::new()));
        assert_eq!(with(&[("PasswordEnableForgotLink", "false")]), None);
        assert_eq!(
            with(&[
                ("PasswordEnableForgotLink", "true"),
                ("ForgotPasswordLink", "https://help.example.com/reset"),
            ]),
            Some("https://help.example.com/reset".into())
        );
    }

    #[test]
    fn sign_up_needs_an_open_server_and_a_way_in() {
        let with = |pairs: &[(&str, &str)]| caps(pairs, &[]).open_sign_up;
        let open = [
            ("EnableOpenServer", "true"),
            ("EnableSignUpWithEmail", "true"),
        ];
        assert!(with(&open));
        assert!(!with(&[("EnableSignUpWithEmail", "true")]));
        assert!(!with(&[("EnableOpenServer", "true")]));
        assert!(!with(&[open[0], open[1], ("EnableUserCreation", "false")]));
    }

    #[test]
    fn parses_versions() {
        assert_eq!("10.5.0".parse(), Ok(Version::new(10, 5, 0)));
        assert_eq!("9.11".parse(), Ok(Version::new(9, 11, 0)));
        assert_eq!("10.5.1-rc2".parse(), Ok(Version::new(10, 5, 1)));
        assert_eq!("10.5.0.13001.abcdef".parse(), Ok(Version::new(10, 5, 0)));
        assert!("dev".parse::<Version>().is_err());
        assert!(Version::new(9, 11, 0) > Version::new(9, 5, 3));
    }

    #[test]
    fn team_edition_fixture_decodes() {
        let caps = team();
        assert_eq!(caps.version, Version::new(10, 5, 0));
        assert!(!caps.licensed);
        assert_eq!(caps.sku, None);
        assert!(caps.email_login && caps.username_login);
        assert!(!caps.ldap);
        assert_eq!(
            caps.sso,
            SsoProviders {
                gitlab: true,
                ..Default::default()
            }
        );
        assert_eq!(caps.collapsed_threads, CollapsedThreads::DefaultOn);
        assert_eq!(caps.max_post_size, 16_383);
        assert_eq!(caps.max_file_size, 104_857_600);
    }

    #[test]
    fn enterprise_fixture_decodes() {
        let caps = enterprise();
        assert!(caps.licensed);
        assert_eq!(caps.sku.as_deref(), Some("enterprise"));
        assert!(caps.ldap);
        assert!(caps.sso.saml && caps.sso.openid && caps.sso.office365);
        assert_eq!(caps.collapsed_threads, CollapsedThreads::AlwaysOn);
        assert!(caps.labels);
        assert!(caps.image_proxy);
    }

    #[test]
    fn sign_in_buttons_take_the_admins_names() {
        let base = load("config_client_team.json");
        let license = load("license_client_unlicensed.json");
        let mut config = base.clone();
        config.insert("SamlLoginButtonText".into(), "Company SSO".into());
        config.insert("GitLabButtonText".into(), "  ".into());
        config.insert("OpenIdButtonText".into(), "Okta".into());
        let sso = ServerCapabilities::from_old_format(&config, &license)
            .unwrap()
            .sso;
        assert_eq!(sso.saml_name.as_deref(), Some("Company SSO"));
        assert_eq!(sso.openid_name.as_deref(), Some("Okta"));
        assert_eq!(sso.gitlab_name, None);
        assert_eq!(team().sso.saml_name, None);
    }

    #[test]
    fn the_sign_in_page_takes_the_custom_brand() {
        let branded = team_with(&[
            ("EnableCustomBrand", "true"),
            ("CustomBrandText", "Welcome to **Acme** chat"),
            ("CustomDescriptionText", "Sign in to Acme"),
        ]);
        assert_eq!(
            branded.custom_brand,
            Some(CustomBrand {
                text: Some("Welcome to **Acme** chat".into())
            })
        );
        assert_eq!(branded.sign_in_title.as_deref(), Some("Sign in to Acme"));
        let off = team_with(&[("CustomBrandText", "Welcome")]);
        assert_eq!(off.custom_brand, None);
        assert_eq!(team().sign_in_title, None);
    }

    #[test]
    fn each_gate_turns_on_and_off() {
        let gate = |key: &str, value: &str| team_with(&[(key, value)]);
        type Gate = fn(&ServerCapabilities) -> bool;
        let cases: [(&str, Gate); 22] = [
            ("EnableBotAccountCreation", |c| c.bot_accounts),
            ("EnableOutgoingWebhooks", |c| c.outgoing_webhooks),
            ("EnableIncomingWebhooks", |c| c.incoming_webhooks),
            ("EnableCommands", |c| c.custom_commands),
            ("EnableLdap", |c| c.ldap),
            ("EnableSignUpWithGitLab", |c| c.sso.gitlab),
            ("EnableSignUpWithGoogle", |c| c.sso.google),
            ("EnableSignUpWithOffice365", |c| c.sso.office365),
            ("EnableSignUpWithOpenId", |c| c.sso.openid),
            ("EnableSaml", |c| c.sso.saml),
            ("EnableCustomEmoji", |c| c.custom_emoji),
            ("EnableLinkPreviews", |c| c.link_previews),
            ("EnableSVGs", |c| c.svgs),
            ("EnableCustomGroups", |c| c.custom_groups),
            ("AllowSyncedDrafts", |c| c.synced_drafts),
            ("PostPriority", |c| c.labels),
            ("HasImageProxy", |c| c.image_proxy),
            ("EnablePublicLink", |c| c.public_links),
            ("EnableUserDeactivation", |c| c.deactivation),
            ("LockTeammateNameDisplay", |c| {
                c.teammate_name_display_locked
            }),
            ("EnableEmailInvitations", |c| c.email_invites),
            ("HideGuestTags", |c| c.hide_guest_tags),
        ];
        for (key, read) in cases {
            assert!(read(&gate(key, "true")), "{key} on");
            assert!(!read(&gate(key, "false")), "{key} off");
        }
        assert!(gate("ExperimentalGroupUnreadChannels", "default_on").unread_section_default);
        assert!(!gate("ExperimentalGroupUnreadChannels", "default_off").unread_section_default);
        assert!(!gate("EnableJoinLeaveMessageByDefault", "false").join_leave_default);
        assert!(gate("EnableJoinLeaveMessageByDefault", "true").join_leave_default);
        assert!(
            !gate("CollapsedThreads", "disabled")
                .collapsed_threads
                .available()
        );
        assert!(
            gate("CollapsedThreads", "default_off")
                .collapsed_threads
                .available()
        );
        assert_eq!(gate("MaxPostSize", "4000").max_post_size, 4000);
        assert_eq!(gate("MaxFileSize", "52428800").max_file_size, 52_428_800);
        assert_eq!(
            gate("PostEditTimeLimit", "300").post_edit_time_limit,
            Some(300)
        );
        assert_eq!(gate("PostEditTimeLimit", "-1").post_edit_time_limit, None);
        assert!(!gate("EnableFileAttachments", "false").file_attachments);
        let phone = |key, value| gate(key, value).phone_rules;
        assert!(!phone("EnableMobileFileDownload", "false").downloads);
        assert!(!phone("EnableMobileFileUpload", "false").uploads);
        assert!(phone("MobileEnableBiometrics", "true").unlock);
        assert!(phone("MobileJailbreakProtection", "true").trusted_only);
        assert!(phone("MobilePreventScreenCapture", "true").hide_screen);
        assert!(phone("MobileEnableSecureFilePreview", "true").view_only);
        assert!(phone("ExperimentalEnableWatermark", "true").watermark);
        assert_eq!(
            phone("SiteName", "Without any of them"),
            PhoneRules {
                unlock: false,
                trusted_only: false,
                hide_screen: false,
                downloads: true,
                uploads: true,
                view_only: false,
                watermark: false,
            }
        );
        assert!(!gate("EnableCustomUserStatuses", "false").custom_statuses);
        assert!(!gate("EnableEmojiPicker", "false").emoji_picker);
        assert!(!gate("ExperimentalViewArchivedChannels", "false").view_archived_channels);
        assert_eq!(
            gate("UniqueEmojiReactionLimitPerPost", "3").reaction_limit,
            Some(3)
        );
        assert_eq!(
            gate("UniqueEmojiReactionLimitPerPost", "0").reaction_limit,
            None
        );
        assert!(!gate("EnableUserTypingMessages", "false").typing);
        assert!(!gate("EnableUserStatuses", "false").user_statuses);
        assert!(gate("RestrictDirectMessage", "team").dms_within_team);
        let rules = gate("PasswordRequireSymbol", "true").password_rules;
        assert!(!rules.accepts("longenough"));
        assert!(rules.accepts("long enough"));
        assert!(
            !gate("PasswordMinimumLength", "12")
                .password_rules
                .accepts("elevenchars")
        );
        assert!(!gate("RestrictDirectMessage", "any").dms_within_team);
        let mut bare = load("config_client_team.json");
        bare.remove("EnableFileAttachments");
        bare.remove("EnableCustomUserStatuses");
        let bare = ServerCapabilities::from_old_format(&bare, &OldFormat::new()).unwrap();
        assert!(bare.file_attachments && bare.custom_statuses);
        assert_eq!(
            gate("TeammateNameDisplay", "full_name")
                .teammate_name_display
                .as_deref(),
            Some("full_name")
        );
    }

    #[test]
    fn the_gif_picker_needs_its_flag_and_a_key() {
        let on = team_with(&[("EnableGifPicker", "true"), ("GiphySdkKey", "key")]);
        assert_eq!(on.giphy_key.as_deref(), Some("key"));
        let off = team_with(&[("EnableGifPicker", "false"), ("GiphySdkKey", "key")]);
        assert_eq!(off.giphy_key, None);
        let keyless = team_with(&[("EnableGifPicker", "true"), ("GiphySdkKey", "")]);
        assert_eq!(keyless.giphy_key, None);
    }

    #[test]
    fn help_links_keep_only_what_the_admin_changed() {
        let license = load("license_client_unlicensed.json");
        let mut config = load("config_client_team.json");
        assert_eq!(
            ServerCapabilities::from_old_format(&config, &license)
                .unwrap()
                .help_links,
            HelpLinks::default(),
            "the fixture keeps Mattermost's defaults"
        );
        config.insert(
            "ReportAProblemLink".into(),
            "https://it.example.com/ticket".into(),
        );
        config.insert("HelpLink".into(), " ".into());
        let links = ServerCapabilities::from_old_format(&config, &license)
            .unwrap()
            .help_links;
        assert_eq!(
            links.report_problem.as_deref(),
            Some("https://it.example.com/ticket")
        );
        assert_eq!(links.help, None);
        assert!(links.any());
    }

    #[test]
    fn the_banner_needs_its_flag_and_text() {
        let on = team_with(&[
            ("EnableBanner", "true"),
            ("BannerText", "Maintenance tonight"),
            ("BannerColor", "#1e325c"),
            ("BannerTextColor", "#ffffff"),
            ("AllowBannerDismissal", "true"),
        ]);
        assert_eq!(
            on.announcement,
            Some(Announcement {
                text: "Maintenance tonight".into(),
                color: "#1e325c".into(),
                text_color: "#ffffff".into(),
                dismissible: true,
            })
        );
        let off = team_with(&[("EnableBanner", "false"), ("BannerText", "Hi")]);
        assert_eq!(off.announcement, None);
        let blank = team_with(&[("EnableBanner", "true"), ("BannerText", "  ")]);
        assert_eq!(blank.announcement, None);
    }

    #[test]
    fn priority_gates_follow_the_config_and_the_license() {
        let licensed = |sku: &str| {
            let mut license = load("license_client_enterprise.json");
            license.insert("SkuShortName".into(), sku.into());
            license
        };
        let unlicensed = load("license_client_unlicensed.json");
        let caps = |pairs: &[(&str, &str)], license: &OldFormat| {
            let mut config = load("config_client_team.json");
            for (key, value) in pairs {
                config.insert((*key).into(), (*value).into());
            }
            ServerCapabilities::from_old_format(&config, license).unwrap()
        };
        let all = [
            ("PostPriority", "true"),
            ("AllowPersistentNotifications", "true"),
            ("ScheduledPosts", "true"),
            ("PersistentNotificationIntervalMinutes", "10"),
            ("PersistentNotificationMaxCount", "3"),
        ];

        let on = caps(&all, &licensed("professional"));
        assert!(on.labels && on.acks);
        assert!(on.persistent && on.scheduled_posts);
        assert_eq!(on.persistent_interval_minutes, 10);
        assert_eq!(on.persistent_max_count, 3);

        // Each gate off hides its feature, and only what depends on it.
        let off = caps(
            &[("PostPriority", "false"), all[1], all[2]],
            &licensed("enterprise"),
        );
        assert!(!off.labels && !off.acks);
        assert!(!off.persistent && off.scheduled_posts);
        let off = caps(
            &[all[0], ("AllowPersistentNotifications", "false")],
            &licensed("enterprise"),
        );
        assert!(off.acks && !off.persistent);
        // Guests need the setting for everyone as well as their own.
        let guests = |everyone: &str| {
            let pairs = [
                all[0],
                ("AllowPersistentNotifications", everyone),
                ("AllowPersistentNotificationsForGuests", "true"),
            ];
            caps(&pairs, &licensed("enterprise")).persistent_guests
        };
        assert!(guests("true") && !guests("false"));
        assert!(!off.scheduled_posts, "ScheduledPosts missing is off");

        // Without a license: labels only; no acknowledgements, persistent
        // notifications or scheduling.
        let free = caps(&all, &unlicensed);
        assert!(free.labels && !free.acks);
        assert!(!free.persistent && !free.scheduled_posts);
        // A server that says acknowledgements are on is believed.
        let told = caps(&[all[0], ("PostAcknowledgements", "true")], &unlicensed);
        assert!(told.acks);
        // Starter has scheduling but not the Professional features.
        let starter = caps(&all, &licensed("starter"));
        assert!(!starter.acks && starter.scheduled_posts);

        let defaults = caps(&[], &unlicensed);
        assert_eq!(defaults.persistent_interval_minutes, 5);
        assert_eq!(defaults.persistent_max_count, 6);
    }

    #[test]
    fn bookmarks_follow_the_flag_or_the_version_and_need_a_license() {
        let caps = |version: &str, flag: Option<&str>, license: &str| {
            let mut config = load("config_client_team.json");
            config.insert("Version".into(), version.into());
            config.remove("FeatureFlagChannelBookmarks");
            if let Some(flag) = flag {
                config.insert("FeatureFlagChannelBookmarks".into(), flag.into());
            }
            ServerCapabilities::from_old_format(&config, &load(license))
                .unwrap()
                .channel_bookmarks
        };
        let licensed = "license_client_enterprise.json";
        assert!(!caps("9.11.0", None, licensed));
        assert!(caps("9.11.0", Some("true"), licensed));
        assert!(caps("12.0.1", None, licensed));
        assert!(!caps("10.5.0", Some("false"), licensed));
        // An unlicensed 10.5 reports the flag on and refuses bookmarks.
        let unlicensed = "license_client_unlicensed.json";
        assert!(!caps("10.5.14", Some("true"), unlicensed));
        assert!(!caps("12.0.1", None, unlicensed));
    }

    #[test]
    fn rejects_servers_below_the_floor() {
        let mut caps = team();
        assert_eq!(caps.minimum_supported(), Ok(()));
        caps.version = Version::new(9, 4, 9);
        let error = caps.minimum_supported().unwrap_err();
        assert_eq!(error.found, Version::new(9, 4, 9));
        assert_eq!(
            error.to_string(),
            "This server runs Mattermost 9.4.9; Matty needs 9.5.0 or later."
        );
        caps.version = MINIMUM_VERSION;
        assert_eq!(caps.minimum_supported(), Ok(()));
    }

    #[test]
    fn a_config_without_a_version_is_an_error() {
        let mut config = load("config_client_team.json");
        config.remove("Version");
        assert!(ServerCapabilities::from_old_format(&config, &OldFormat::new()).is_err());
    }
}
