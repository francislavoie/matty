//! What the app draws. Everything is ready to show: names are resolved,
//! Markdown is parsed, and emoji are characters.

use serde::{Deserialize, Serialize};

use super::commands::CommandRow;
use super::details::{Detail, OwnDetail};
use super::groups::GroupRow;
use super::hooks::{IntegrationList, IntegrationMade};
use super::integrations::{CardAction, Choice, Form, FormProblem};
use super::sections::SectionSort;
use super::suggestions::Suggestion;
use super::teams::{JoinableTeam, TeamAbout};

/// A notification about a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// Where it was written, or by whom.
    pub title: String,
    /// What it says.
    pub body: String,
    /// Who wrote it, where the title is not their name, or empty.
    pub author: String,
    /// What they wrote: the body without the author.
    pub words: String,
    /// The message's channel.
    pub channel_id: String,
    /// The message.
    pub post_id: String,
    /// The thread it is in, or empty.
    pub root_id: String,
    /// The message whose thread an answer goes to, or empty when there is
    /// nothing to answer.
    pub reply_to: String,
}

/// The addresses of a server's own pages, where its admin set them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerPages {
    /// Where to get help.
    pub help: Option<String>,
    /// Its terms of use.
    pub terms: Option<String>,
    /// Its privacy policy.
    pub privacy: Option<String>,
}

/// Something changed on screen. Each event replaces what the last one of its
/// kind said.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreEvent {
    /// Something to notify the user about, unless it is on screen.
    Notice {
        /// What to say.
        notice: Notice,
    },
    /// More about an open channel.
    About {
        /// The channel.
        channel_id: String,
        /// What there is to know.
        about: ChannelAbout,
    },
    /// A channel's pinned messages, newest first.
    Pinned {
        /// The channel.
        channel_id: String,
        /// The messages.
        rows: Vec<ActivityRow>,
    },
    /// What one of the user's messages said, after `load_versions`.
    Versions {
        /// The message.
        post_id: String,
        /// The message as it is, then each earlier version, newest first.
        rows: Vec<Version>,
    },
    /// A channel's files, newest first, after `load_files`.
    Files {
        /// The channel.
        channel_id: String,
        /// The files.
        rows: Vec<FoundFile>,
    },
    /// Where the user is signed in, last used first, after `load_devices`.
    Devices {
        /// The devices.
        rows: Vec<Device>,
    },
    /// The user's password is the new one.
    PasswordChanged,
    /// The user's account is deactivated, which ended their session.
    Deactivated,
    /// The server did not deactivate it. `CoreEvent::Failed` says why.
    NotDeactivated,
    /// The key for an authenticator app, after `new_mfa_key`.
    MfaKey {
        /// The key, to type.
        key: String,
        /// What opens an authenticator app on this phone with it.
        link: String,
    },
    /// Signing in asks for a code from an authenticator app from now on, or no
    /// longer.
    MfaChanged {
        /// It does.
        on: bool,
    },
    /// The user's personal access tokens, after `load_tokens`.
    Tokens {
        /// The tokens.
        rows: Vec<AccessToken>,
        /// The secret of the one just made, which is never sent again.
        created: Option<String>,
    },
    /// The apps that act for the user, after `load_apps`.
    Apps {
        /// The apps.
        rows: Vec<AuthorizedApp>,
    },
    /// The signed-in user. It comes before the first `Home`.
    Me {
        /// The signed-in user.
        me: Box<Me>,
        /// What they may do in the open team.
        rights: TeamRights,
    },
    /// The user's teams, and the channels of the open one.
    Home {
        /// Every team.
        teams: Vec<TeamTab>,
        /// The open team.
        team_id: String,
        /// Its channels, in the user's own order, without the Direct Messages
        /// category: `messages` has those.
        sections: Vec<ChannelSection>,
        /// Every direct and group message, newest first.
        messages: Vec<ChannelRow>,
    },
    /// Whether the server can be reached.
    Connection {
        /// It answers, or has only just stopped.
        online: bool,
        /// Everything has come from it once, so a list that is empty is empty.
        loaded: bool,
        /// It shows nothing until the user has multi-factor authentication.
        needs_mfa: bool,
        /// A proxy in front of it wants another authentication secret than
        /// the account has.
        needs_secret: bool,
    },
    /// The account was signed out. Nothing follows.
    SignedOut {
        /// The server ended the session, and the user has to sign in again.
        expired: bool,
    },
    /// An open channel's messages, oldest first, without replies.
    Channel {
        /// Channel id.
        id: String,
        /// Its messages.
        posts: PostChanges,
        /// They run to the newest one. After `show_message` they can stop
        /// short of it, and `load_newer` brings the next.
        at_end: bool,
        /// They run from the channel's first one.
        at_start: bool,
    },
    /// An open channel's messages could not be loaded, and the phone has none
    /// from before. Opening it again tries again.
    NotLoaded {
        /// Channel id.
        channel_id: String,
    },
    /// The message `show_message` asked for could not be had.
    NotShown {
        /// Its channel.
        channel_id: String,
    },
    /// The message `show_message` asked for is a reply, which only its thread
    /// shows.
    InThread {
        /// The message.
        post_id: String,
        /// The thread's first message.
        root_id: String,
    },
    /// What a link `follow_link` was given leads to.
    Linked {
        /// The link.
        url: String,
        /// Where it goes.
        place: LinkPlace,
    },
    /// A button press or a menu's choice no longer waits for the server.
    ActionDone {
        /// The message.
        post_id: String,
        /// The button or the menu.
        action_id: String,
    },
    /// An integration has a form to fill in, or changed the one on screen. It
    /// goes in place of the one before it.
    Form {
        /// The form.
        form: Form,
    },
    /// What an integration said about a form that was sent.
    FormAnswered {
        /// The form.
        number: u32,
        /// It is done, so the form closes.
        done: bool,
        /// What is wrong with it.
        problems: Vec<FormProblem>,
    },
    /// The choices `look_up` asked for.
    FormChoices {
        /// The form.
        number: u32,
        /// The field.
        name: String,
        /// What had been typed.
        typed: String,
        /// The choices.
        choices: Vec<Choice>,
    },
    /// The commands for what is in a box, now that the server has added its
    /// own.
    Commands {
        /// The channel.
        channel_id: String,
        /// The thread, or empty.
        root_id: String,
        /// What was in the box.
        text: String,
        /// The commands.
        rows: Vec<CommandRow>,
    },
    /// The suggestions for the word being typed, now that the server has added
    /// its own.
    Suggestions {
        /// The channel.
        channel_id: String,
        /// The thread, or empty.
        root_id: String,
        /// What was in the box up to the cursor.
        before: String,
        /// The suggestions.
        rows: Vec<Suggestion>,
    },
    /// GIFs to pick from, what `search_gifs` asked for.
    Gifs {
        /// What was searched for, or empty for what is popular.
        query: String,
        /// Where these start.
        offset: u32,
        /// The GIFs.
        rows: Vec<GifChoice>,
        /// Where the next ones start, if there are more.
        next: Option<u32>,
        /// They could not be loaded.
        failed: bool,
    },
    /// The server ran a command, or did not.
    CommandRan {
        /// The channel.
        channel_id: String,
        /// The thread, or empty.
        root_id: String,
        /// Why not, in the server's words.
        problem: Option<String>,
        /// A link to follow now, or empty.
        goto: String,
    },
    /// What `search` found.
    Found {
        /// What was searched for.
        terms: String,
        /// The messages, newest first, with every page asked for so far.
        rows: Vec<ActivityRow>,
        /// The files with it in their name or text, newest first.
        files: Vec<FoundFile>,
        /// How many pages those are.
        pages: u32,
        /// There are more pages.
        more: bool,
        /// The next page could not be loaded.
        more_failed: bool,
        /// Why there is nothing, when the search did not work.
        problem: Option<String>,
        /// Where these are from.
        reach: SearchReach,
    },
    /// The messages the user saved, after `load_saved`.
    Saved {
        /// The messages.
        rows: Vec<ActivityRow>,
    },
    /// An open thread: its first message, then the replies.
    Thread {
        /// The first message's id.
        root_id: String,
        /// The messages.
        posts: PostChanges,
        /// There are older replies, which `load_older_replies` brings.
        older: bool,
        /// They could not be loaded.
        older_failed: bool,
    },
    /// The open team's Activity.
    Activity {
        /// Mentions of the user and threads they follow, newest first.
        rows: Vec<ActivityRow>,
        /// How many unread messages in them mention the user.
        mentions: i32,
        /// There are mentions older than this moment, in milliseconds since
        /// 1970. `load_older_mentions` adds some.
        mentions_from: Option<i64>,
        /// They could not be loaded.
        mentions_failed: bool,
        /// Between mentions and threads together, nothing is missing until
        /// this moment.
        all_from: Option<i64>,
        /// How many followed threads have unread replies.
        threads: i32,
        /// The user follows older threads too. `load_older_threads` adds some.
        older: bool,
        /// They could not be loaded.
        older_failed: bool,
    },
    /// Every message the user began and has not sent, newest first.
    Drafts {
        /// The drafts.
        rows: Vec<DraftRow>,
    },
    /// What the server sends for the user later, soonest first.
    Scheduled {
        /// The messages.
        rows: Vec<ScheduledRow>,
    },
    /// The server did not take what `schedule_message` gave it.
    NotScheduled {
        /// Why, in a sentence.
        message: String,
    },
    /// The people `load_people` asked for, by name.
    People {
        /// Everyone but the signed-in user.
        rows: Vec<PersonRow>,
    },
    /// The team's public channels and the private ones the user is in, by
    /// name, after `browse_channels`.
    Directory {
        /// The channels, with the archived ones the server lists.
        rows: Vec<OpenChannel>,
    },
    /// Who is in a channel, after `load_members`, in a team, after
    /// `load_team_people`, or in a user group, after `load_group_people`.
    Members {
        /// The channel, the team or the group.
        channel_id: String,
        /// Everyone in it, by name.
        rows: Vec<PersonRow>,
    },
    /// The people of the team who are not in a channel, after `find_addable`.
    Addable {
        /// The channel.
        channel_id: String,
        /// The people, by name.
        rows: Vec<PersonRow>,
    },
    /// The server's user groups, when it has any or can have them.
    Groups {
        /// The groups, by name.
        rows: Vec<GroupRow>,
    },
    /// A team's integrations, after `load_integrations` or a change.
    Integrations {
        /// The team.
        team_id: String,
        /// The kinds the server has on.
        lists: Vec<IntegrationList>,
        /// Why some of them did not load.
        problem: Option<String>,
        /// What the change made, if anything. It is not sent again.
        made: Option<IntegrationMade>,
        /// The number of the change it answers, or 0.
        number: u32,
    },
    /// A change to an integration failed. `Failed` says why.
    IntegrationNotChanged {
        /// The change's number.
        number: u32,
    },
    /// The teams the user can join, after `browse_teams`.
    JoinableTeams {
        /// The teams, by name.
        rows: Vec<JoinableTeam>,
    },
    /// A team's settings, after `load_team` and each change to them.
    TeamAbout {
        /// The settings.
        about: TeamAbout,
    },
    /// The user is in the team they asked to join, and can open it.
    TeamJoined {
        /// The team.
        team_id: String,
    },
    /// Who can be invited to a team, after `find_invitable`.
    Invitable {
        /// The team.
        team_id: String,
        /// The link that lets anyone join it, unless the user may not have it.
        link: Option<String>,
        /// People can be invited by email.
        by_email: bool,
        /// They can be invited as guests too.
        guests: bool,
        /// The people on the server who are not in it, by name.
        rows: Vec<PersonRow>,
    },
    /// What became of the people the user added or invited.
    Invited {
        /// How many are in the team or have an email.
        sent: u32,
        /// Who is not, each with the server's reason.
        refused: Vec<String>,
    },
    /// The conversation `message_person` asked for is ready to open, or the
    /// channel the user joined or created.
    Opened {
        /// The conversation.
        channel: ChannelRow,
        /// The people it was asked for by, when it is not a channel.
        people: Vec<String>,
    },
    /// Someone is typing. It holds for five seconds, unless it comes again.
    Typing {
        /// The channel they write in.
        channel_id: String,
        /// The thread they reply in, or empty.
        root_id: String,
        /// Who it is.
        user_id: String,
        /// Their name.
        name: String,
        /// False once what they wrote is there.
        typing: bool,
    },
    /// Something the user asked for did not happen.
    Failed {
        /// Why, in a sentence.
        message: String,
    },
    /// Someone's profile picture, as an encoded image.
    Avatar {
        /// Whose it is.
        user_id: String,
        /// The image file. Empty when they have none anymore.
        bytes: Vec<u8>,
    },
    /// A team's icon, as an encoded image.
    TeamIcon {
        /// The team's id.
        team_id: String,
        /// The image file. Empty when it has none anymore.
        bytes: Vec<u8>,
    },
    /// A custom emoji's picture, as an encoded image.
    CustomEmoji {
        /// Its name, without colons.
        name: String,
        /// The image file.
        bytes: Vec<u8>,
    },
    /// The first message `jump_to_date` found, if any.
    DateFound {
        /// The channel's id.
        channel_id: String,
        /// The message.
        post_id: Option<String>,
    },
    /// The teams everyone in a group message is in, where it may become a
    /// channel.
    CommonTeams {
        /// The group message's id.
        channel_id: String,
        /// Their ids and names.
        teams: Vec<(String, String)>,
    },
    /// A message `move_message` took to another channel is there.
    Moved,
    /// The link `make_public_link` asked for.
    PublicLink {
        /// The file's id.
        file_id: String,
        /// Its link, which works without signing in.
        link: String,
    },
    /// What an admin added to someone's profile.
    Details {
        /// Whose it is.
        user_id: String,
        /// What it says, in the admin's order.
        rows: Vec<Detail>,
    },
    /// What an admin added to the user's own profile.
    OwnDetails {
        /// All of it, in the admin's order.
        rows: Vec<OwnDetail>,
    },
    /// The server's terms of service, which the user has to accept before
    /// going on, or nothing once they did.
    Terms {
        /// The terms' id, or empty.
        id: String,
        /// What they say.
        blocks: Vec<RichBlock>,
        /// The server's name.
        site: String,
    },
    /// Notes, saved replies or what else the app asks for as it draws changed.
    Chosen,
    /// The server's own emoji changed.
    OwnEmoji {
        /// The names of all of them.
        names: Vec<String>,
    },
    /// An image that `load_image` asked for.
    Image {
        /// The file's id.
        file_id: String,
        /// The image file. Null when it could not be loaded.
        bytes: Option<Vec<u8>>,
    },
    /// Where a file `upload` was given is.
    Upload {
        /// The id it was given.
        id: String,
        /// How far it is.
        state: Transfer,
    },
    /// Where a file `download` was asked for is.
    Download {
        /// The file's id.
        file_id: String,
        /// How far it is.
        state: Transfer,
    },
}

/// A file on its way to or from the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Transfer {
    /// From 0 to 1.
    Moving {
        /// How much of it is there.
        progress: f32,
    },
    /// All of it is there.
    Done {
        /// An upload's id on the server, for `send_message`, or where a
        /// download is on the phone.
        result: String,
    },
    /// It did not get there.
    Failed {
        /// Why, in a sentence.
        reason: String,
    },
}

/// The signed-in user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Me {
    /// User id, which `CoreEvent::Avatar` uses.
    pub id: String,
    /// Without the `@`.
    pub username: String,
    /// The name to show.
    pub name: String,
    /// What they can change about themselves.
    pub profile: Profile,
    /// What of it their sign-in service keeps to itself.
    pub locks: ProfileLocks,
    /// The service they sign in through, such as "GitLab", which also keeps
    /// their password. Empty when Mattermost does.
    pub sign_in: String,
    /// Whether signing in asks for a code from an authenticator app.
    pub mfa: Mfa,
    /// They may make personal access tokens.
    pub has_tokens: bool,
    /// The server makes links to files that work without signing in.
    pub has_public_links: bool,
    /// The server lets people deactivate their own account.
    pub can_deactivate: bool,
    /// Profiles have details an admin added.
    pub has_details: bool,
    /// The server lets apps act for the people who allow it.
    pub has_apps: bool,
    /// What notifies them.
    pub notify: MyNotify,
    /// Their time zone.
    pub zone: ZoneChoice,
    /// How they want things shown.
    pub display: Display,
    /// What their server runs, such as "Mattermost 10.5.0, Team Edition".
    /// Empty until it says.
    pub server_version: String,
    /// The pages its admin has for the people on it.
    pub server_pages: ServerPages,
    /// They chose a picture, so it can be removed.
    pub has_picture: bool,
    /// Whether others see them as here, when known.
    pub presence: Option<Presence>,
    /// Their custom status, if they set one.
    pub status: Option<StatusLine>,
    /// Those they set before, newest first.
    pub recent_statuses: Vec<StatusOffer>,
    /// A new email address counts only once they open the link sent there.
    pub verifies_email: bool,
    /// The server lets people set custom statuses.
    pub has_statuses: bool,
    /// The server sends messages later for them.
    pub can_schedule: bool,
    /// They may mark a message as important or urgent.
    pub can_prioritize: bool,
    /// They may ask those who read a message to say so.
    pub can_ask_ack: bool,
    /// The most characters the server takes in a message.
    pub longest_message: i32,
    /// The server lets messages carry files.
    pub takes_files: bool,
    /// The server offers GIFs for messages.
    pub has_gifs: bool,
    /// People can add emoji of their own.
    pub has_own_emoji: bool,
    /// What the server's admin tells everyone.
    pub announcement: Option<AdminNote>,
    /// What the server's admin asks of phones, once the server has said.
    pub rules: Option<PhoneRules>,
    /// The server's address without `https://`.
    pub server: String,
    /// What its admin calls the server, or else its address. Empty until the
    /// server has said so.
    pub site: String,
}

/// What a server's admin asks of phones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneRules {
    /// Face ID, a fingerprint or the phone's passcode opens the app.
    pub unlock: bool,
    /// Jailbroken and rooted phones stay out.
    pub trusted_only: bool,
    /// Screenshots and recordings show nothing.
    pub hide_screen: bool,
    /// Files can be fetched to the phone.
    pub downloads: bool,
    /// Files are looked at in the app and never leave it.
    pub view_only: bool,
    /// Who is signed in is written across the screen.
    pub watermark: bool,
}

impl From<matty_api::capabilities::PhoneRules> for PhoneRules {
    fn from(rules: matty_api::capabilities::PhoneRules) -> Self {
        Self {
            unlock: rules.unlock,
            trusted_only: rules.trusted_only,
            hide_screen: rules.hide_screen,
            downloads: rules.downloads,
            view_only: rules.view_only,
            watermark: rules.watermark,
        }
    }
}

/// Whether signing in asks for a code from an authenticator app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mfa {
    /// The server does not offer it to this user.
    #[default]
    Unavailable,
    /// The user can turn it on.
    Off,
    /// The user can turn it off.
    On,
    /// It is on, and the server wants it to stay on.
    Required,
}

/// Lets a script act as the user.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessToken {
    /// Which one, which is no secret.
    pub id: String,
    /// What it is for, in the user's words.
    pub description: String,
    /// It works.
    pub active: bool,
}

/// An app the user let act for them.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorizedApp {
    /// Which one.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// What it does. It may be empty.
    pub description: String,
    /// Its page on the web, if it has one.
    pub homepage: Option<String>,
}

/// What users can change about themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// Given name.
    pub first_name: String,
    /// Family name.
    pub last_name: String,
    /// Nickname.
    pub nickname: String,
    /// Job title.
    pub position: String,
    /// Without the `@`.
    pub username: String,
    /// Email address.
    pub email: String,
}

/// What is wrong with a [`Profile`] that the user typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileProblems {
    /// Why the server does not take the username.
    pub username: Option<String>,
    /// Why it is no email address.
    pub email: Option<String>,
}

/// What the user may do in a team. A guest usually may do none of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamRights {
    /// See its public channels, and join them.
    pub browse: bool,
    /// Make public channels.
    pub create_public: bool,
    /// Make private channels.
    pub create_private: bool,
    /// Invite people to it.
    pub invite: bool,
    /// Choose its admins and remove people.
    pub manage: bool,
    /// Join other teams on this server.
    pub join_teams: bool,
    /// Make teams on this server.
    pub create_teams: bool,
    /// Leave it.
    pub leave: bool,
    /// Make user groups, on the whole server.
    pub create_groups: bool,
    /// Manage its integrations.
    pub integrate: bool,
}

/// A device the user is signed in on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its session's id.
    pub id: String,
    /// What it is, such as "iOS" or "Mac OS · Chrome".
    pub name: String,
    /// When it was last used, in milliseconds since 1970.
    pub active_at: i64,
}

/// What a new password has to have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PasswordRules {
    /// The fewest characters.
    pub min_length: u32,
    /// A lowercase letter.
    pub lowercase: bool,
    /// An uppercase letter.
    pub uppercase: bool,
    /// A number.
    pub number: bool,
    /// A symbol.
    pub symbol: bool,
}

/// Why a new password cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordProblem {
    /// It does not meet the rules.
    Weak,
    /// The two times it was typed differ.
    Mismatch,
    /// It is the one the user has.
    Same,
}

/// Which parts of a profile only the user's sign-in service changes, such as
/// the company's directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfileLocks {
    /// First and last name.
    pub name: bool,
    /// Nickname.
    pub nickname: bool,
    /// Job title.
    pub position: bool,
    /// Username.
    pub username: bool,
    /// Email address.
    pub email: bool,
    /// Picture.
    pub picture: bool,
}

/// A custom status: an emoji and a line of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    /// The emoji's Mattermost name.
    pub name: String,
    /// The character, or empty for a custom emoji, whose picture
    /// `CoreEvent::CustomEmoji` has.
    pub emoji: String,
    /// The text, which can be empty.
    pub text: String,
    /// When it clears, in milliseconds since 1970, or 0 when it does not.
    pub until: i64,
}

/// A custom status to set again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusOffer {
    /// The emoji's Mattermost name.
    pub name: String,
    /// The character, or empty for a custom emoji.
    pub emoji: String,
    /// The text, which can be empty.
    pub text: String,
    /// When it cleared.
    pub clear: ClearAfter,
}

/// When a custom status clears. The app works out the moment in the phone's
/// own time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearAfter {
    /// It stays.
    Never,
    /// In 30 minutes.
    HalfHour,
    /// In an hour.
    Hour,
    /// In four hours.
    FourHours,
    /// At the end of the day.
    Today,
    /// At the end of Sunday.
    Week,
    /// At a moment of its own, such as when the status it changes ended.
    Moment,
}

impl ClearAfter {
    /// Each with its name on the server, which has none for a status that
    /// stays.
    const NAMES: [(Self, &str); 7] = [
        (Self::Never, ""),
        (Self::HalfHour, "thirty_minutes"),
        (Self::Hour, "one_hour"),
        (Self::FourHours, "four_hours"),
        (Self::Today, "today"),
        (Self::Week, "this_week"),
        (Self::Moment, "date_and_time"),
    ];

    /// Its name on the server.
    pub(crate) fn server_name(self) -> &'static str {
        let named = Self::NAMES.iter().find(|(clear, _)| *clear == self);
        named.map_or("", |(_, name)| name)
    }

    /// The one to offer again for what the server calls `name`. A moment of
    /// its own has passed.
    pub(crate) fn again(name: &str) -> Self {
        let named = Self::NAMES.iter().find(|(_, known)| *known == name);
        match named {
            Some((Self::Moment, _)) => Self::Today,
            Some((clear, _)) => *clear,
            None => Self::Never,
        }
    }
}

/// A channel of the team, which the user may not be in.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenChannel {
    /// The channel.
    pub channel: ChannelRow,
    /// The user is in it.
    pub joined: bool,
}

/// Someone to write to.
#[derive(Clone, Debug, PartialEq)]
pub struct PersonRow {
    /// User id, for their picture.
    pub id: String,
    /// Without the `@`.
    pub username: String,
    /// The name to show.
    pub name: String,
    /// Whether they are here, when known.
    pub presence: Option<Presence>,
    /// They are an admin of the channel whose members are listed.
    pub admin: bool,
    /// Their first and last name, when that is not the name to show.
    pub full_name: String,
    /// What they do, in their own words, or empty.
    pub position: String,
    /// Their custom status.
    pub status: Option<StatusLine>,
    /// How far their clock is ahead of UTC, in seconds, when known.
    pub clock: Option<i32>,
    /// A program and not a person.
    pub bot: bool,
    /// Someone from outside, who sees only a few channels.
    pub guest: bool,
    /// An admin of the whole server.
    pub server_admin: bool,
}

/// Whether someone is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Here now.
    Online,
    /// Here, but idle.
    Away,
    /// Not to be disturbed.
    Busy,
    /// Not here.
    Offline,
    /// Out of office: an automatic reply is on. Only the server sets it.
    Out,
}

/// A message the user began and has not sent.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftRow {
    /// Where it goes.
    pub channel: ChannelRow,
    /// The thread it replies to, or empty.
    pub root_id: String,
    /// What the user wrote so far.
    pub text: String,
    /// What goes with it.
    pub files: Vec<DraftFile>,
    /// When they last changed it, in milliseconds since 1970.
    pub at: i64,
}

/// How a message is marked by who writes it. Replies have none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SendPriority {
    /// The label it gets.
    pub level: Option<Priority>,
    /// It asks those who read it to say so.
    pub ack: bool,
    /// It notifies those it mentions again and again until they do. Only for
    /// an urgent one.
    pub persistent: bool,
}

/// A message the server sends for the user later.
#[derive(Clone, Debug, PartialEq)]
pub struct ScheduledRow {
    /// Which one, for `change_scheduled` and the like.
    pub id: String,
    /// The channel it goes to.
    pub channel_id: String,
    /// The same, unless the user can no longer open it.
    pub channel: Option<ChannelRow>,
    /// The thread it replies to, or empty.
    pub root_id: String,
    /// What it says, as written.
    pub text: String,
    /// What goes with it.
    pub files: Vec<DraftFile>,
    /// How it is marked, when it is.
    pub priority: Option<SendPriority>,
    /// When it is sent, in milliseconds since 1970.
    pub at: i64,
    /// Why it could not be sent then.
    pub problem: Option<String>,
}

/// A file that goes with a draft or a scheduled message.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftFile {
    /// Its id on the server, for `send_message` and `save_draft`.
    pub id: String,
    /// Its name, once the server has said it.
    pub name: String,
    /// What to show of it, when it is a picture.
    pub image: Option<ImageTile>,
}

/// A team the user can switch to.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamTab {
    /// Team id.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// Something in it is unread.
    pub unread: bool,
    /// How many messages mention the user.
    pub mentions: i32,
}

/// What a channel is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelKind {
    /// Anyone in the team can join.
    #[default]
    Public,
    /// By invitation.
    Private,
    /// A conversation with one person.
    Direct,
    /// A conversation with a few people.
    Group,
}

/// One of the user's categories, such as Favorites.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelSection {
    /// Category id.
    pub id: String,
    /// The name to show.
    pub title: String,
    /// Its channels, in order.
    pub channels: Vec<ChannelRow>,
    /// The user made it, so they can rename and delete it.
    pub custom: bool,
    /// How its channels are ordered.
    pub sort: SectionSort,
    /// The user muted it, with every channel in it.
    pub muted: bool,
    /// It is closed, and only shows what is unread.
    pub collapsed: bool,
    /// The server keeps it, so it can be closed, sorted and moved. One that
    /// only this phone puts together can not.
    pub kept: bool,
}

/// A color to mark a channel with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorTag {
    /// What it is kept by.
    pub name: String,
    /// What it is called.
    pub label: String,
    /// Red, green and blue, as `0xRRGGBB`.
    pub color: u32,
}

/// A channel or a direct message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelRow {
    /// Channel id.
    pub id: String,
    /// What it is.
    pub kind: ChannelKind,
    /// The user's own name for it, or else `real_name`.
    pub name: String,
    /// The channel's name, or the other person's.
    pub real_name: String,
    /// The color the user marked it with.
    pub tag: Option<ColorTag>,
    /// The user hid it from Home until something happens there.
    pub hidden: bool,
    /// It has not happened yet.
    pub away: bool,
    /// It has unread messages and is not muted.
    pub unread: bool,
    /// How many unread messages mention the user.
    pub mentions: i32,
    /// The user muted it.
    pub muted: bool,
    /// When that ends by itself, in milliseconds since 1970.
    pub muted_until: Option<i64>,
    /// When its last message arrived, in milliseconds since 1970.
    pub last_post_at: i64,
    /// The other person in a direct message, for their picture.
    pub user_id: Option<String>,
    /// Whether they are here, when known.
    pub presence: Option<Presence>,
    /// The other person's custom status.
    pub status: Option<StatusLine>,
    /// The user's direct message with themselves.
    pub is_me: bool,
    /// The last message of a direct or group message on one line, starting
    /// with who wrote it where that is not clear. Empty when the phone does
    /// not have it.
    pub preview: String,
    /// A bot or an integration wrote it, and not the other person.
    pub preview_bot: bool,
    /// How many people are in the channel, or 0 when not known.
    pub members: i32,
    /// What the channel is for, or empty.
    pub purpose: String,
    /// The user can leave it. Everyone stays in the team's first channel.
    pub can_leave: bool,
    /// It is in the user's Favorites.
    pub favorite: bool,
    /// It is archived: its messages can be read, and nobody can write.
    pub archived: bool,
}

/// More about an open channel, and what the user may do in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelAbout {
    /// What its admins put at its top.
    pub banner: Option<AdminNote>,
    /// Its banner as saved, shown or not. None when the user may not change it.
    pub banner_settings: Option<BannerSettings>,
    /// Its header as written, or empty.
    pub header: String,
    /// The header to show.
    pub header_blocks: Vec<RichBlock>,
    /// How many messages are pinned in it.
    pub pinned: i32,
    /// Who made it, or empty when that is not known.
    pub made_by: String,
    /// When that was, in milliseconds since 1970.
    pub made_at: i64,
    /// People on other servers are in it too.
    pub shared: bool,
    /// The user may write in it.
    pub can_post: bool,
    /// It is with someone whose account is deactivated, who gets no messages.
    pub deactivated: bool,
    /// The user may change its name, purpose and header.
    pub can_edit: bool,
    /// The user may add people.
    pub can_add: bool,
    /// The user may remove people.
    pub can_remove: bool,
    /// The user may choose its admins.
    pub can_set_admins: bool,
    /// The user may archive it.
    pub can_archive: bool,
    /// It is archived, which leaves nothing of the above.
    pub archived: bool,
    /// It is archived and the user may bring it back.
    pub can_unarchive: bool,
    /// The user may make it private, or public when it is private.
    pub can_convert: bool,
    /// What it notifies the user's phones about.
    pub notify: ChannelNotify,
    /// Words that are marked in its messages, on this phone.
    pub words: Vec<String>,
    /// The links and files kept at its top.
    pub bookmarks: Bookmarks,
}

/// A channel's bookmarks, and what the user may do with them. All of it is
/// false where the server has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bookmarks {
    /// The bookmarks, in their order.
    pub rows: Vec<Bookmark>,
    /// The user may add one, and there is room for it.
    pub can_add: bool,
    /// The user may change them.
    pub can_edit: bool,
    /// The user may delete them.
    pub can_delete: bool,
    /// The user may change their order.
    pub can_move: bool,
}

/// A link or a file kept at the top of a channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    /// Its id, which changes when someone edits another's.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// The name of the emoji that stands before it, or empty.
    pub emoji_name: String,
    /// The character for that. Empty for a custom emoji, whose picture
    /// `CoreEvent::CustomEmoji` has.
    pub emoji: String,
    /// What `follow_link` takes. Null for a file.
    pub link: Option<String>,
    /// Its name is another site than its link goes to.
    pub disguise: Option<Disguise>,
    /// The file. Null for a link.
    pub file: Option<FileRow>,
}

/// Why a bookmark cannot be saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookmarkProblem {
    /// Its link is not a web address.
    Link,
    /// A file's needs a name.
    NoName,
    /// Its name is longer than 64 characters.
    LongName,
}

/// What a channel notifies the user's phones about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelNotify {
    /// Which messages, or none for the user's `usual`.
    pub level: Option<NotifyLevel>,
    /// Which messages in channels without a choice of their own.
    pub usual: NotifyLevel,
    /// Every reply in threads the user follows, not only mentions. It counts
    /// where only mentions notify.
    pub replies: bool,
    /// @channel, @here and @all do not count as mentions.
    pub ignore_everyone: bool,
    /// The user follows each new thread in it.
    pub follow_threads: bool,
}

/// Which messages notify.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifyLevel {
    /// All of them.
    All,
    /// Mentions and direct messages.
    #[default]
    Mentions,
    /// None.
    Nothing,
}

/// What notifies the user, everywhere but where a channel says otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MyNotify {
    /// The server sends notifications to phones.
    pub to_phones: bool,
    /// Which messages notify the user's phones.
    pub level: NotifyLevel,
    /// When they do.
    pub when: NotifyWhen,
    /// Every reply in threads the user follows, not only mentions.
    pub replies: bool,
    /// The user's first name counts as a mention.
    pub first_name: bool,
    /// So do @channel, @here and @all.
    pub everyone: bool,
    /// So do these words.
    pub keywords: Vec<String>,
    /// The server emails about mentions and direct messages while they are
    /// away. `None` when it sends no such emails.
    pub email: Option<bool>,
    /// It also does about every reply in threads they follow.
    pub email_replies: bool,
    /// What answers direct messages for them. `None` when the server has no
    /// automatic replies.
    pub auto_reply: Option<AutoReply>,
}

/// What the server answers direct messages with while someone is out of office.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoReply {
    /// It does now.
    pub on: bool,
    /// The words. Empty until the user writes some.
    pub message: String,
}

/// The time zone others see the user in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZoneChoice {
    /// The one they picked, such as "Europe/Berlin". `None` when it follows
    /// their phone.
    pub picked: Option<String>,
    /// The phone's, when it says.
    pub phone: Option<String>,
}

/// How present the user may be for their phones to be notified.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifyWhen {
    /// Whatever their status.
    Always,
    /// When away or offline.
    #[default]
    Away,
    /// Only when offline.
    Offline,
}

/// A change to the user's `MyNotify`.
#[derive(Clone, Debug)]
pub enum MyNotifyChange {
    /// Its `level`.
    Level(NotifyLevel),
    /// Its `when`.
    When(NotifyWhen),
    /// Its `replies`.
    Replies(bool),
    /// Its `first_name`.
    FirstName(bool),
    /// Its `everyone`.
    Everyone(bool),
    /// Adds `keywords`, as typed: commas separate several.
    AddKeywords(String),
    /// Takes one of `keywords` out.
    RemoveKeyword(String),
    /// Its `email`.
    Email(bool),
    /// Its `email_replies`.
    EmailReplies(bool),
    /// Its `auto_reply`.
    AutoReply(AutoReply),
}

/// How the user wants things shown, in all of Mattermost's apps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    /// What people are called. `None` when the server decides.
    pub names: Option<NameStyle>,
    /// How times read.
    pub clock: Clock,
    /// `:)` shows as an emoji.
    pub emoticons: bool,
    /// Messages show what their first link leads to. `None` when the server
    /// has no previews.
    pub link_previews: Option<bool>,
    /// Those previews start closed.
    pub collapse_previews: bool,
    /// Messages say when others join and leave.
    pub joins: bool,
    /// Replies stay in their threads, instead of the channel.
    pub threads: bool,
    /// The user decides that, not the server.
    pub may_choose_threads: bool,
    /// Unread channels have a section of their own.
    pub group_unreads: bool,
}

/// Mattermost's own, until the account's are known.
impl Default for Display {
    fn default() -> Self {
        Self {
            names: Some(NameStyle::Nickname),
            clock: Clock::Phone,
            emoticons: true,
            link_previews: Some(true),
            collapse_previews: false,
            joins: true,
            threads: true,
            may_choose_threads: false,
            group_unreads: false,
        }
    }
}

/// What people are called. One without that name has the next: a nickname, a
/// full name, a username.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NameStyle {
    /// By nickname.
    Nickname,
    /// By first and last name.
    FullName,
    /// By username.
    Username,
}

/// How times read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clock {
    /// As the phone is set, when the user never chose.
    Phone,
    /// 4:10 PM.
    Hours12,
    /// 16:10.
    Hours24,
}

/// A change to the user's `Display`.
#[derive(Clone, Copy, Debug)]
pub enum DisplayChange {
    /// Its `names`.
    Names(NameStyle),
    /// Its `clock`.
    Clock(Clock),
    /// Its `emoticons`.
    Emoticons(bool),
    /// Its `link_previews`.
    LinkPreviews(bool),
    /// Its `collapse_previews`.
    CollapsePreviews(bool),
    /// Its `joins`.
    Joins(bool),
    /// Its `threads`.
    Threads(bool),
    /// Its `group_unreads`.
    GroupUnreads(bool),
}

/// A change to a channel's `ChannelNotify`.
#[derive(Clone, Copy, Debug)]
pub enum NotifyChange {
    /// Its `level`.
    Level(Option<NotifyLevel>),
    /// Its `replies`.
    Replies(bool),
    /// Its `ignore_everyone`.
    IgnoreEveryone(bool),
    /// Its `follow_threads`.
    FollowThreads(bool),
}

/// Why something is in Activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    /// A message mentions the user.
    Mention,
    /// The newest reply in a thread the user started.
    ReplyToMe,
    /// The newest reply in another thread the user follows.
    Reply,
    /// A followed thread whose newest reply is not on the phone: the row
    /// shows the message that started it.
    Thread,
    /// It was searched for, or saved.
    Message,
}

/// One line in Activity.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityRow {
    /// Why it is there.
    pub kind: ActivityKind,
    /// The message shown.
    pub post_id: String,
    /// The first message of its thread, or empty for one in the channel.
    pub root_id: String,
    /// Where it is.
    pub channel: ChannelRow,
    /// Who wrote it, for their picture.
    pub user_id: String,
    /// The integration that posted it for them, which `author` then names.
    pub webhook: Option<Webhook>,
    /// Their name.
    pub author: String,
    /// Their first name, or what `author` says without one.
    pub first_name: String,
    /// A bot or an integration wrote it.
    pub bot: bool,
    /// The server sent it for its author, who is out of office.
    pub auto_reply: bool,
    /// The signed-in user wrote it.
    pub mine: bool,
    /// When it happened, in milliseconds since 1970.
    pub at: i64,
    /// The user has not read it.
    pub unread: bool,
    /// It is in a thread the user follows.
    pub in_thread: bool,
    /// How many replies its thread has, when it stands for one.
    pub replies: i32,
    /// How many of those the user has not read.
    pub new_replies: i32,
    /// When the user wants to see it again, in milliseconds since 1970, while
    /// that is still to come.
    pub snoozed_until: Option<i64>,
    /// When the user pinned its thread to the top.
    pub pinned_at: Option<i64>,
    /// The user marked the mention, or what they saved, as done.
    pub done: bool,
    /// The user's private note on it, if it is saved.
    pub note: String,
    /// The day it is to be done by, if it is saved, as `2026-12-25`.
    pub due: Option<String>,
    /// Files go with it.
    pub has_files: bool,
    /// Its text links to a web page.
    pub has_links: bool,
    /// How it is marked, when it is.
    pub priority: Option<SendPriority>,
    /// Its text on one line, without links. Empty when it is only files or
    /// an integration's cards.
    pub spans: Vec<Span>,
}

/// An integration that posts under a name and a picture of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Webhook {
    /// The address of its picture, which `load_icon` takes, if it has one.
    pub icon: Option<String>,
    /// The username of the person who made it, or empty until known.
    pub made_by: String,
}

/// How much a message matters to its author.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    /// Read it soon.
    Important,
    /// Read it now.
    Urgent,
}

/// Who acknowledged a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Acknowledgements {
    /// The user ids of who did, the signed-in user's too. `people` has more
    /// about them.
    pub by: Vec<String>,
    /// The user did.
    pub mine: bool,
    /// The user may do so now.
    pub can_acknowledge: bool,
    /// Until when the user can take theirs back, in milliseconds since 1970,
    /// or 0.
    pub undo_until: i64,
    /// The names of those the user's own message asks who have yet to.
    pub waiting: Vec<String>,
}

/// A message that is deleted some time after it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Burn {
    /// The user has yet to open it, and only sees that it is there.
    Concealed,
    /// They opened it.
    Revealed {
        /// When it goes, in milliseconds since 1970.
        expire_at: i64,
    },
    /// They wrote it.
    Mine,
}

/// What goes to another channel with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    /// Its whole thread, which the server moves.
    Thread,
    /// The message alone: it is sent there and then deleted here.
    Message,
}

/// The messages of a channel or a thread, as what is new since the app last got
/// them. Most of the time that is one message, and reading and drawing all of
/// them again takes a phone longer than a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct PostChanges {
    /// Counts the lists sent. This one is `number`, and says what became of the
    /// one called `base`, or 0 when it has all of its messages itself.
    pub number: u32,
    /// The list this one changes.
    pub base: u32,
    /// For each message, where it was in that list, or -1 for the next of
    /// `rows`.
    pub from: Vec<i32>,
    /// The messages that are new or not as they were.
    pub rows: Vec<PostRow>,
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct PostRow {
    /// Message id.
    pub id: String,
    /// The channel it is in.
    pub channel_id: String,
    /// The first message of the thread it replies in, or empty.
    pub root_id: String,
    /// That message, when this one shows in the channel away from it.
    pub reply_to: Option<ReplyTo>,
    /// Who wrote it, for their picture.
    pub user_id: String,
    /// The integration that posted it for them, which `author` then names.
    pub webhook: Option<Webhook>,
    /// Their name.
    pub author: String,
    /// A bot or an integration wrote it.
    pub bot: bool,
    /// The server sent it for its author, who is out of office.
    pub auto_reply: bool,
    /// An AI agent wrote it: the username of who posted it for the agent, or
    /// empty when the agent did.
    pub ai_generated: Option<String>,
    /// The label its author gave it.
    pub priority: Option<Priority>,
    /// It is deleted some time after it is read.
    pub burn: Option<Burn>,
    /// Its author asked for acknowledgements.
    pub acks: Option<Acknowledgements>,
    /// The signed-in user wrote it.
    pub mine: bool,
    /// When, in milliseconds since 1970.
    pub created_at: i64,
    /// The message above is by the same person, a few minutes earlier.
    pub continues: bool,
    /// The first message the user has not read: the "New messages" line goes
    /// above it.
    pub first_unread: bool,
    /// It was edited.
    pub edited: bool,
    /// The user may see what it said before.
    pub has_versions: bool,
    /// The server has not confirmed it yet.
    pub sending: bool,
    /// Why it could not be sent. It stays on the phone until the user tries
    /// again or deletes it.
    pub failed: Option<String>,
    /// What the user may take to another channel, if anything.
    pub moves: Option<Moves>,
    /// The user may still change its text.
    pub can_edit: bool,
    /// The user may delete it.
    pub can_delete: bool,
    /// The user may add to the reactions it has, and take theirs back.
    pub can_react: bool,
    /// The user may also add an emoji it does not have yet: the server offers
    /// emoji, and takes more different ones on a message.
    pub can_react_anew: bool,
    /// It can be pinned: its channel is not archived.
    pub can_pin: bool,
    /// The user may take the preview of its link off.
    pub can_remove_preview: bool,
    /// The user may report it to the team's content reviewers.
    pub can_flag: bool,
    /// Mattermost wrote it, such as "Ada joined the channel".
    pub system: bool,
    /// Only the user can see it, until they dismiss it.
    pub private: bool,
    /// Why it is folded to one line until the user asks to see it.
    pub hidden: Option<Hidden>,
    /// The people it mentions who are not in the channel, when the user may add
    /// them.
    pub to_add: Vec<String>,
    /// The user saved it.
    pub saved: bool,
    /// It is pinned to the channel.
    pub pinned: bool,
    /// The user follows the thread it starts.
    pub following: bool,
    /// The text.
    pub blocks: Vec<RichBlock>,
    /// The text as it was written, in Markdown, to copy.
    pub source: String,
    /// Reactions, in the order they were first used.
    pub reactions: Vec<ReactionChip>,
    /// Attached images. `load_image` fetches one.
    pub images: Vec<ImageTile>,
    /// Other attached files. `download` fetches one.
    pub files: Vec<FileRow>,
    /// What an integration attached.
    pub cards: Vec<Card>,
    /// The meeting its first such link joins.
    pub meeting: Option<Meeting>,
    /// What its first link leads to.
    pub preview: Option<Preview>,
    /// How many replies its thread has.
    pub replies: i32,
    /// When the newest of them was written, in milliseconds since 1970, or 0.
    pub last_reply_at: i64,
    /// Who replied last, the newest first, for their pictures. Not all of them.
    pub repliers: Vec<Replier>,
    /// How many people replied.
    pub replied: i32,
    /// How many replies the user has not read, in a thread they follow.
    pub new_replies: i32,
    /// How many of those mention the user.
    pub reply_mentions: i32,
}

/// Someone who replied in a thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Replier {
    /// User id.
    pub user_id: String,
    /// Their name.
    pub name: String,
}

/// A meeting someone can join from a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    /// Whose it is, such as "Google Meet".
    pub service: String,
    /// Its link.
    pub url: String,
}

/// Why a message is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
    /// The user hid who wrote it.
    Person,
    /// It has a word the user muted.
    Word,
}

/// What a reply that shows in the channel answers.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyTo {
    /// Who wrote it.
    pub author: String,
    /// A bot or an integration wrote it.
    pub bot: bool,
    /// Its text on one line. Empty when it is only files or cards.
    pub text: String,
}

/// What reporting a message to the content reviewers asks.
#[derive(Clone, Debug)]
pub struct FlagForm {
    /// The reasons to choose from.
    pub reasons: Vec<String>,
    /// A comment has to be written.
    pub comment_required: bool,
}

/// What a message said before it was edited, or says now.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// When it was written so, in milliseconds since 1970.
    pub at: i64,
    /// The text.
    pub blocks: Vec<RichBlock>,
    /// The text as it was written, in Markdown.
    pub source: String,
}

/// Which side of its column a table's text keeps to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnSide {
    /// Where the text begins.
    #[default]
    Start,
    /// The middle.
    Center,
    /// Where the text ends.
    End,
}

/// One paragraph-like part of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum RichBlock {
    /// Plain text.
    Paragraph {
        /// The text.
        spans: Vec<Span>,
    },
    /// A heading.
    Heading {
        /// 1 (largest) to 6.
        level: i32,
        /// The text.
        spans: Vec<Span>,
    },
    /// A block of code.
    Code {
        /// As written after the three backticks, or empty.
        language: String,
        /// The code.
        code: String,
    },
    /// A quote, which holds blocks of its own.
    Quote {
        /// What is quoted.
        blocks: Vec<RichBlock>,
    },
    /// One line of a list.
    ListItem {
        /// 0 for the outer list.
        depth: i32,
        /// `•`, `1.`, `☐` or `☑`.
        marker: String,
        /// The text.
        spans: Vec<Span>,
    },
    /// A table.
    Table {
        /// Rows of cells; the first row is the header.
        rows: Vec<Vec<Vec<Span>>>,
        /// Which side each column keeps to.
        sides: Vec<ColumnSide>,
    },
    /// Pictures on the web, next to each other in the text.
    Pictures {
        /// Each of them.
        pictures: Vec<WrittenPicture>,
    },
    /// A horizontal line.
    Rule,
}

/// A picture written into a message.
#[derive(Clone, Debug, PartialEq)]
pub struct WrittenPicture {
    /// The picture, named by its description.
    pub image: ImageTile,
    /// What `follow_link` takes, when the picture is a link.
    pub url: Option<String>,
    /// Its description names another site than it goes to.
    pub disguise: Option<Disguise>,
}

/// A link that reads as one site and goes to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Disguise {
    /// The site its text names.
    pub shown: String,
    /// The site it goes to.
    pub real: String,
}

/// A run of text in one style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    /// What to show.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Struck through.
    pub strike: bool,
    /// Code.
    pub code: bool,
    /// What `follow_link` takes: a web page, an email, a phone number, or the
    /// person, channel or hashtag it names. Other links are only text.
    pub url: Option<String>,
    /// The link's text names another site than it goes to.
    pub disguise: Option<Disguise>,
    /// It names a person, a group or a channel.
    pub mention: bool,
    /// It names the signed-in user.
    pub mentions_me: bool,
    /// A custom emoji's name. `CoreEvent::CustomEmoji` has the picture;
    /// `text` is what to show without it.
    pub custom_emoji: Option<String>,
}

/// One emoji under a message and how many people used it.
#[derive(Clone, Debug, PartialEq)]
pub struct ReactionChip {
    /// Its name, which `toggle_reaction` takes.
    pub name: String,
    /// The character, or empty for a custom emoji.
    pub emoji: String,
    /// `CoreEvent::CustomEmoji` has the picture.
    pub custom: bool,
    /// How many people.
    pub count: i32,
    /// The user is one of them.
    pub mine: bool,
    /// Who used it, by user id, the first of them first.
    pub by: Vec<String>,
}

/// An attached image, or one on the web, before its picture is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageTile {
    /// What `load_image` takes: a file's id, or the address of one on the web.
    pub file_id: String,
    /// The file's name.
    pub name: String,
    /// In pixels, 0 when unknown.
    pub width: i32,
    /// In pixels, 0 when unknown.
    pub height: i32,
    /// It moves, which only the file itself shows.
    pub animated: bool,
}

/// How far a search looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchReach {
    /// All that the server has.
    #[default]
    Server,
    /// What is on the phone, while the server still looks.
    PhoneFirst,
    /// What is on the phone, as the server did not answer.
    Phone,
}

/// One of the server's own emoji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnEmoji {
    /// Its id.
    pub id: String,
    /// Its name, without colons.
    pub name: String,
    /// The user may delete it: they added it, or they run the server.
    pub can_delete: bool,
}

/// A channel's banner, to change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerSettings {
    /// It is shown.
    pub enabled: bool,
    /// What it says, in Markdown.
    pub text: String,
    /// What is behind it, as `0xRRGGBB`.
    pub color: u32,
}

/// A line that stands out at the top of a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct AdminNote {
    /// What it says.
    pub spans: Vec<Span>,
    /// What is behind it, as `0xRRGGBB`.
    pub color: u32,
    /// The color of its words, as `0xRRGGBB`.
    pub text_color: u32,
    /// The user may close it.
    pub can_close: bool,
}

/// A GIF to put in a message.
#[derive(Clone, Debug, PartialEq)]
pub struct GifChoice {
    /// A small one to pick it by, named as GIPHY does.
    pub image: ImageTile,
    /// What a message says to show it.
    pub text: String,
}

/// An attached file that is not a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct FileRow {
    /// What `download` takes.
    pub id: String,
    /// The file's name.
    pub name: String,
    /// In bytes.
    pub size: i64,
}

/// A file out of its message, in a list of them.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundFile {
    /// What `download` takes.
    pub id: String,
    /// The file's name.
    pub name: String,
    /// In bytes.
    pub size: i64,
    /// What it is, by its name.
    pub kind: FileKind,
    /// What to show of it, when it is a picture.
    pub image: Option<ImageTile>,
    /// The message it is in.
    pub post_id: String,
    /// Where that is.
    pub channel: ChannelRow,
    /// Who sent it.
    pub author: String,
    /// A bot sent it, or an integration in a channel that was opened.
    pub bot: bool,
    /// When, in milliseconds since 1970.
    pub at: i64,
}

/// The kinds of file a list can be narrowed to, as in Mattermost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Text to read.
    Document,
    /// A table.
    Spreadsheet,
    /// Slides.
    Presentation,
    /// Text for a computer.
    Code,
    /// A picture.
    Image,
    /// Sound.
    Audio,
    /// A film.
    Video,
    /// Anything else.
    Other,
}

/// A box an integration puts under a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The line at its side, as `0xRRGGBB`.
    pub color: Option<u32>,
    /// What goes above the box.
    pub above: Vec<RichBlock>,
    /// Who it is from, or empty.
    pub author: String,
    /// Its title, or empty.
    pub title: String,
    /// The web page its title opens.
    pub link: Option<String>,
    /// The title names another site than that.
    pub disguise: Option<Disguise>,
    /// Its text.
    pub text: Vec<RichBlock>,
    /// Its facts.
    pub fields: Vec<CardField>,
    /// Its buttons and menus.
    pub actions: Vec<CardAction>,
    /// The small line at its end, or empty.
    pub footer: String,
    /// Its picture.
    pub image: Option<ImageTile>,
}

/// What a message's first link leads to, shown under its text.
#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    /// A web page.
    Page {
        /// Its address.
        url: String,
        /// It calls itself another site than that.
        disguise: Option<Disguise>,
        /// The site's name, or empty.
        site: String,
        /// Its title, or the address of a page without one.
        title: String,
        /// What it says about itself, or empty.
        text: String,
        /// Its picture.
        image: Option<ImageTile>,
    },
    /// A picture on the web.
    Picture {
        /// The picture.
        image: ImageTile,
    },
    /// Another message.
    Quote {
        /// Its link.
        url: String,
        /// Who wrote it. Empty until the phone knows their name.
        author: String,
        /// A bot or an integration wrote it.
        bot: bool,
        /// Its channel, or empty for a direct or group message.
        channel: String,
        /// When it was written, in milliseconds since 1970.
        at: i64,
        /// Its text, on one line.
        spans: Vec<Span>,
        /// How many files are with it.
        files: i32,
    },
}

/// Where a message can be forwarded to.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one at a time, and gone once a screen has it"
)]
pub enum ForwardPlace {
    /// To anyone: it is public.
    Anywhere,
    /// Only back to where it is.
    Home(ForwardHome),
    /// The phone does not know where it is, so nowhere.
    Unknown,
}

/// The only place a message can be forwarded to, when it is not public: nobody
/// else could open it.
#[derive(Clone, Debug)]
pub struct ForwardHome {
    /// Where the message is.
    pub channel: ChannelRow,
    /// Why it stays there.
    pub reason: String,
}

/// What to do with a link someone tapped.
#[derive(Clone, Debug)]
pub enum LinkStep {
    /// Open it outside Matty.
    Outside {
        /// Ask first: it is no web page, so it may start another app.
        ask: bool,
    },
    /// Show a team, or its threads.
    Team {
        /// The team.
        team_id: String,
        /// Its threads.
        threads: bool,
    },
    /// Ask whether to join the team the link invites to.
    Invite,
    /// Search for a hashtag.
    Search {
        /// What to search for.
        terms: String,
    },
    /// Show who is in a user group.
    Group {
        /// The group.
        group: GroupRow,
    },
    /// Wait for `CoreEvent::Linked`.
    Wait,
    /// Nothing.
    Nothing,
}

/// Where a link into Matty goes.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkPlace {
    /// A conversation.
    Channel {
        /// The channel.
        channel: ChannelRow,
        /// The message to show, or empty.
        post_id: String,
    },
    /// A channel the user can join.
    Join {
        /// The channel.
        channel: ChannelRow,
        /// The message to show after that, or empty.
        post_id: String,
    },
    /// Someone.
    Person {
        /// The person.
        person: PersonRow,
    },
    /// Nowhere the user can go.
    Nowhere {
        /// Why.
        reason: String,
    },
}

/// A fact on a card, such as "Status" and "Done".
#[derive(Clone, Debug, PartialEq)]
pub struct CardField {
    /// What it is about.
    pub title: String,
    /// What it says.
    pub text: Vec<RichBlock>,
}

/// An emoji to pick.
#[derive(Clone, Debug)]
pub struct EmojiChoice {
    /// Its Mattermost name, which `toggle_reaction` takes.
    pub name: String,
    /// The character, or empty for a custom emoji: `CoreEvent::CustomEmoji`
    /// has its picture.
    pub emoji: String,
    /// Words to find it by.
    pub words: String,
    /// The group it is listed in, such as `food-drink`. A custom emoji's is
    /// empty.
    pub group: String,
    /// It in each of the five skin tones, lightest first, or none.
    pub tones: Vec<EmojiTone>,
}

/// An emoji in a skin tone.
#[derive(Clone, Debug)]
pub struct EmojiTone {
    /// Its Mattermost name.
    pub name: String,
    /// The character.
    pub emoji: String,
}
