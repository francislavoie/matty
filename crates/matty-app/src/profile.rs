//! A user's profile card (PLAN G9, M2 in §3), opened from an avatar in the
//! transcript: who they are, whether they are around, and the two things
//! people do from there: message them or mention them. "View profile"
//! opens the same in the right pane.

use gpui_icons::LucideIcon;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Global, InteractiveElement as _, IntoElement,
    ParentElement as _, Rgba, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::people_lists::{DndAllowed, OnlineWatch, Vips};
use crate::settings::{ClockFormat, MENTION_LIST_PEOPLE_MAX};
use crate::sidebar::Presence;
use crate::style::{
    self, Palette, TypeStyleExt as _, col, ghost_icon, glyph, id, metrics, muted_icon, one_line,
    row, scaled,
};
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    button::{Button, ButtonSize, ButtonVariant},
    popover::popover_popup,
    theme::UiTheme,
};
use crate::{channel, clock, hidden_users, settings, t, user_notes};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use matty_api::models::User;

/// What the card knows about a user; sync fills it from the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserProfile {
    /// The server's user id, which sync needs to open a direct message.
    pub user_id: SharedString,
    pub username: SharedString,
    pub display_name: SharedString,
    /// Job title or role, when the user set one.
    pub position: Option<SharedString>,
    pub presence: Presence,
    /// The custom status, when set and not expired (#221).
    pub status: Option<crate::custom_status::StatusLine>,
    /// The user's IANA time zone, such as `Europe/Berlin`, when they
    /// share one; the card shows the time there.
    pub time_zone: Option<SharedString>,
    /// BOT or GUEST beside the name, as in Mattermost (#992).
    pub tag: Option<AuthorTag>,
    /// The email address, when the server shares it (#1012).
    pub email: Option<SharedString>,
    /// When they were last active, in milliseconds since the epoch, while
    /// they are not online and share it; the card says "Last online …"
    /// when the server has `EnableLastActiveTime` on (#1052).
    pub last_active: Option<std::num::NonZeroI64>,
    /// First and last name, when set: the card's title whatever the
    /// name display setting, as in Mattermost.
    pub full_name: Option<SharedString>,
    /// System Admin, Team Admin or Channel Admin beside the username, as Mattermost's
    /// card shows it.
    pub role: Option<AdminRole>,
    /// The signed-in user's own card: Edit profile instead of Mention and
    /// Add to channel, as Mattermost's.
    pub own: bool,
    /// Custom profile attributes an admin defined (Enterprise), in order;
    /// `None` until loaded.
    pub attributes: Option<std::sync::Arc<[matty_api::models::ProfileAttribute]>>,
}

/// An admin role the profile card names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminRole {
    System,
    Team,
    Channel,
}

impl AdminRole {
    pub fn label(self) -> SharedString {
        match self {
            Self::System => t!("profile-role-system-admin"),
            Self::Team => t!("profile-role-team-admin"),
            Self::Channel => t!("profile-role-channel-admin"),
        }
    }
}

/// The kind of account a name belongs to, when it is not a member's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorTag {
    Bot,
    Guest,
    /// On the server's out-of-office reply.
    AutoReply,
    /// From another server, through a shared channel: a mark, not a chip,
    /// as in Mattermost.
    Remote,
}

impl AuthorTag {
    pub fn of(user: &User) -> Option<Self> {
        if user.is_bot {
            Some(Self::Bot)
        } else if !user.remote_id.is_empty() {
            Some(Self::Remote)
        } else if user
            .roles
            .split_whitespace()
            .any(|role| role == "system_guest")
        {
            Some(Self::Guest)
        } else {
            None
        }
    }

    /// The tag as shown: none for a guest when the admin turned guest
    /// tags off (`HideGuestTags`).
    pub fn shown(user: &User, guest_tags: bool) -> Option<Self> {
        Self::of(user).filter(|tag| guest_tags || *tag != Self::Guest)
    }

    pub fn label(self) -> SharedString {
        match self {
            Self::Bot => t!("author-tag-bot"),
            Self::Guest => t!("author-tag-guest"),
            Self::AutoReply => t!("author-tag-auto-reply"),
            Self::Remote => t!("author-tag-remote"),
        }
    }
}

/// The small BOT or GUEST tag after a name.
pub fn author_tag(tag: AuthorTag, cx: &App) -> AnyElement {
    if tag == AuthorTag::Remote {
        return mark(LucideIcon::Blend, tag.label(), cx);
    }
    tag_chip(tag.label(), cx).into_any_element()
}

/// A small icon after a name that says `tip` when hovered.
fn mark(icon: LucideIcon, tip: SharedString, cx: &App) -> AnyElement {
    let icon = muted_icon(icon, metrics::ICON_SMALL, UiTheme::read(cx));
    style::tipped(tip, icon).into_any_element()
}

/// The mark after the name on a post an AI agent wrote, with `tooltip`
/// saying so, as Mattermost's sparkle does.
pub fn ai_mark(tooltip: SharedString, cx: &App) -> AnyElement {
    mark(LucideIcon::Sparkles, tooltip, cx)
}

/// The mark beside a person's name when the user keeps a private note
/// about them (#1717): hovered, it shows the note. `None` without a
/// note, and while sharing the screen, which [`crate::user_notes::note`]
/// already hides.
pub fn note_mark(user_id: &str, cx: &App) -> Option<AnyElement> {
    let note = user_notes::note(user_id, cx).filter(|note| !note.trim().is_empty())?;
    let tip = t!("profile-note-mark", note = note);
    Some(mark(LucideIcon::StickyNote, tip, cx))
}

fn tag_chip(label: SharedString, cx: &App) -> Div {
    let theme = UiTheme::read(cx);
    div()
        .flex_shrink_0()
        .px(theme.space(1.))
        .rounded(theme.radius.sm)
        .bg(theme.colors.muted)
        .text_color(theme.colors.muted_foreground)
        .text_size(theme.text(10.))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .child(label)
}

/// The time now in `zone`, the way the user's clock setting prints times;
/// `None` for a zone this system does not know.
pub fn local_time(zone: &str, clock: ClockFormat) -> Option<String> {
    let zone = TimeZone::get(zone).ok()?;
    let now = Timestamp::now().to_zoned(zone);
    Some(clock.format(now.hour() as u16 * 60 + now.minute() as u16))
}

/// The clock in `zone` at `at`, when it reads differently from `viewer`'s
/// then: a message's time "for them" (#1786). `None` for an unknown zone or
/// one keeping the viewer's time. Their zone today, not where they were.
pub fn their_clock(
    zone: &str,
    viewer: &TimeZone,
    at: Timestamp,
    clock: ClockFormat,
) -> Option<String> {
    let (minutes, _) = clock_elsewhere(zone, viewer, at)?;
    Some(clock.format(minutes))
}

/// How far `zone`'s clock runs from the viewer's, as Mattermost's profile
/// card words it: "5.5 hr ahead", "3 hr behind"; `None` when the two clocks
/// agree or `zone` is unknown.
pub fn time_apart(zone: &str, viewer: &TimeZone, at: Timestamp) -> Option<SharedString> {
    let theirs = TimeZone::get(zone).ok()?.to_offset(at).seconds();
    let ours = viewer.to_offset(at).seconds();
    let minutes = (theirs - ours) / 60;
    if minutes == 0 {
        return None;
    }
    let hours = minutes.unsigned_abs() as f64 / 60.;
    let hours = if minutes % 60 == 0 {
        format!("{hours:.0}")
    } else {
        format!("{}", (hours * 100.).round() / 100.)
    };
    Some(if minutes > 0 {
        t!("profile-time-ahead", hours = hours)
    } else {
        t!("profile-time-behind", hours = hours)
    })
}

/// One clock among a channel's members (#1532): minutes since midnight
/// there, how many share it, and whether it is night there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub minutes: u16,
    pub people: usize,
    pub late: bool,
}

/// Deduplicates non-bot members' IANA time zones into `(zone_name, member_count)`.
fn count_zones(people: &[UserProfile]) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for person in people {
        if person.tag == Some(AuthorTag::Bot) {
            continue;
        }
        if let Some(zone) = person.time_zone.as_deref() {
            *counts.entry(zone).or_insert(0) += 1;
        }
    }
    counts
}

/// Computes both grouped member local times and shared work hours in a single
/// pass over deduplicated IANA time zones.
pub fn channel_clock_summary(
    people: &[UserProfile],
    at: Timestamp,
    viewer: &TimeZone,
) -> (Vec<LocalTime>, Option<Option<(u16, u16)>>) {
    let counts = count_zones(people);
    let mut by_offset: HashMap<i32, LocalTime> = HashMap::new();
    let mut work_offsets: Vec<i32> = Vec::new();
    for (zone_name, people_count) in counts {
        let Ok(zone) = TimeZone::get(zone_name) else {
            continue;
        };
        let offset = zone.to_offset(at).seconds();
        by_offset
            .entry(offset)
            .and_modify(|time| time.people += people_count)
            .or_insert_with(|| {
                let there = at.to_zoned(zone);
                work_offsets.push(offset / 60);
                LocalTime {
                    minutes: there.hour() as u16 * 60 + there.minute() as u16,
                    people: people_count,
                    late: channel::late_hour(there.hour()),
                }
            });
    }
    let mut times: Vec<(i32, LocalTime)> = by_offset.into_iter().collect();
    times.sort_by(|(a_offset, a), (b_offset, b)| {
        b.people.cmp(&a.people).then(a_offset.cmp(b_offset))
    });
    let overlap = (work_offsets.len() >= 2)
        .then(|| work_overlap(&work_offsets, viewer.to_offset(at).seconds() / 60));
    (times.into_iter().map(|(_, time)| time).collect(), overlap)
}

/// The longest stretch when everyone is at work (#1803), taking work as
/// 09:00 to 17:00 on their own clock, as start and end minutes on the
/// viewer's. Offsets are in minutes; it counts quarter hours around the
/// UTC day, so a stretch may run past midnight.
fn work_overlap(offsets: &[i32], viewer: i32) -> Option<(u16, u16)> {
    const STEP: i32 = 15;
    const DAY: i32 = 24 * 60;
    let at_work = |utc: i32| {
        offsets.iter().all(|offset| {
            let local = (utc + offset).rem_euclid(DAY);
            (9 * 60..17 * 60).contains(&local)
        })
    };
    let slots: Vec<bool> = (0..DAY / STEP).map(|slot| at_work(slot * STEP)).collect();
    if slots.iter().all(|&on| on) || !slots.iter().any(|&on| on) {
        return None;
    }
    // Start counting after a slot that is off, so a stretch over UTC
    // midnight stays whole.
    let count = slots.len();
    let first_off = slots.iter().position(|&on| !on)?;
    let (mut best, mut run_start, mut run) = ((0, 0), 0, 0);
    for step in 1..=count {
        let slot = (first_off + step) % count;
        if slots[slot] {
            if run == 0 {
                run_start = slot;
            }
            run += 1;
            if run > best.1 {
                best = (run_start, run);
            }
        } else {
            run = 0;
        }
    }
    let clock = |utc: i32| (utc + viewer).rem_euclid(DAY) as u16;
    let start = best.0 as i32 * STEP;
    Some((clock(start), clock(start + best.1 * STEP)))
}

/// `zone`'s clock at `at` when it differs from `viewer`'s (#1713):
/// minutes since midnight there, and whether it is night there; `None`
/// for the viewer's own offset or an unknown zone.
pub fn clock_elsewhere(zone: &str, viewer: &TimeZone, at: Timestamp) -> Option<(u16, bool)> {
    let zone = TimeZone::get(zone).ok()?;
    if zone.to_offset(at) == viewer.to_offset(at) {
        return None;
    }
    let there = at.to_zoned(zone);
    Some((
        there.hour() as u16 * 60 + there.minute() as u16,
        channel::late_hour(there.hour()),
    ))
}

/// The zone this device is set to, by its IANA name.
pub fn device_zone() -> Option<String> {
    TimeZone::system().iana_name().map(str::to_owned)
}

/// Every zone a user may pick, by IANA name, sorted.
pub fn zones() -> &'static [&'static str] {
    static ZONES: OnceLock<Vec<&'static str>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let mut zones: Vec<&'static str> = jiff::tz::db()
            .available()
            .map(|name| &*Box::leak(name.as_str().to_owned().into_boxed_str()))
            .filter(|name| name.contains('/') && !name.starts_with("Etc/")) // i18n-ignore: a zone prefix
            .collect();
        zones.sort_unstable();
        zones.dedup();
        zones
    })
}

/// The `timezone` props that tell the server the device's zone, as the
/// official clients send at start (#1016): `None` when the user picked a
/// zone by hand or the server already has this one.
pub fn automatic_zone_update(
    props: &HashMap<String, String>,
    device: &str,
) -> Option<HashMap<String, String>> {
    let automatic = props.get("useAutomaticTimezone").map(String::as_str);
    if automatic == Some("false") || device.is_empty() {
        return None;
    }
    if automatic == Some("true")
        && props.get("automaticTimezone").map(String::as_str) == Some(device)
    {
        return None;
    }
    let mut next = props.clone();
    next.insert("useAutomaticTimezone".into(), "true".into());
    next.insert("automaticTimezone".into(), device.into());
    next.entry("manualTimezone".into()).or_default();
    Some(next)
}

/// The zone a user's `timezone` props name: the automatic one when they
/// chose it, else the manual one; `None` when neither is set.
pub fn time_zone(props: &HashMap<String, String>) -> Option<SharedString> {
    matty_model::presence::time_zone(props).map(|zone| SharedString::from(zone.to_owned()))
}

/// "Last online 5 min ago", "… 3 hr ago", "… yesterday" or "… on
/// November 20", as Mattermost words it; `None` within the last minute,
/// when Mattermost says nothing.
pub fn last_online(at: i64, now: &jiff::Zoned) -> Option<SharedString> {
    let ago = now.timestamp().as_millisecond() - at;
    let minute = 60 * 1000;
    let hour = 60 * minute;
    if ago <= minute {
        None
    } else if ago < hour {
        Some(t!("profile-last-online-minutes", minutes = ago / minute))
    } else if ago < 24 * hour {
        Some(t!("profile-last-online-hours", hours = ago / hour))
    } else if ago < 48 * hour {
        Some(t!("profile-last-online-yesterday"))
    } else {
        let then = Timestamp::from_millisecond(at)
            .ok()?
            .to_zoned(now.time_zone().clone());
        Some(t!(
            "profile-last-online-date",
            date = clock::long_date(then.date(), false, then.year() != now.year())
        ))
    }
}

/// A card action: the view that opens the card decides what it does.
pub type ProfileAction = Box<dyn Fn(&mut Window, &mut App)>;

/// A [`ProfileAction`] the card hands to more than one of its buttons.
type SharedAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// The card's actions, wired by the view that opens it.
pub struct ProfileActions {
    pub on_message: ProfileAction,
    /// Mention, or on the user's own card Edit profile, which callers do
    /// by closing the card and dispatching [`EditProfile`].
    pub on_mention: ProfileAction,
    /// "View profile", which opens the profile in the right pane.
    pub on_view: ProfileAction,
    /// "Add to channel", which picks one of the team's channels for the
    /// person to join (#212); `None` for the user's own card.
    pub on_add_to_channel: Option<ProfileAction>,
    /// "Set a status" on the user's own card while they have none, which
    /// callers do by closing the card and dispatching [`SetStatus`].
    pub on_set_status: Option<ProfileAction>,
    /// Closes the card, before an action the card does itself, such as
    /// opening the note editor.
    pub on_close: ProfileAction,
    /// The channel the card was opened in, which "Find their messages"
    /// searches (#1528); `None` searches everywhere.
    pub channel: Option<ChannelOfCard>,
}

/// Reads, when the card's button is pressed, which channel its view shows.
pub type ChannelOfCard = Box<dyn Fn(&App) -> Option<SharedString>>;

/// Runs a search for a person's messages in the window that searches:
/// their username and the channel's id, if any (#1528).
pub type Find = Rc<dyn Fn(SharedString, Option<SharedString>, &mut App)>;

/// How the signed-in window runs "Find their messages"; None while signed
/// out.
#[derive(Clone, Default)]
pub struct FindMessages(pub Option<Find>);

impl Global for FindMessages {}

/// How the signed-in window opens a link from a profile field, the way it
/// opens a link in a message; `None` while signed out, when a link goes to
/// the browser (#2458).
#[derive(Default)]
pub struct OpenLink(pub Option<OpenLinkHandler>);

impl gpui_kit::Global for OpenLink {}

/// Opens a link from a profile field.
pub type OpenLinkHandler = Rc<dyn Fn(SharedString, &mut App)>;

/// Opens a link a profile field holds: a phone number and an e-mail
/// address always go to the system, a page goes through the window's link
/// seam when there is one, and to the browser otherwise.
fn open_field_link(link: SharedString, cx: &mut gpui_kit::App) {
    let page = !link.starts_with("mailto:") && !link.starts_with("tel:");
    let seam = page
        .then(|| cx.try_global::<OpenLink>().and_then(|seam| seam.0.clone()))
        .flatten();
    match seam {
        Some(open) => open(link, cx),
        None => crate::browser::open(&link, cx),
    }
}

/// When the user's direct message with each person last had a message,
/// by their user id (#1860), from the sidebar; the profile card says it.
#[derive(Default)]
pub struct TalkedAt(pub HashMap<SharedString, i64>);

impl Global for TalkedAt {}

impl TalkedAt {
    /// Keeps the direct messages' last activity from the sidebar's rows.
    pub fn set(rows: HashMap<SharedString, i64>, cx: &mut App) {
        if cx.try_global::<Self>().is_none_or(|known| known.0 != rows) {
            cx.set_global(Self(rows));
        }
    }

    /// "Last message together: Mon", while not sharing the screen.
    fn line(user_id: &str, cx: &App) -> Option<SharedString> {
        if user_notes::sharing(cx) {
            return None;
        }
        let at = *cx.try_global::<Self>()?.0.get(user_id)?;
        let when = crate::sidebar::short_ago(at, &clock::now())?;
        Some(t!("profile-talked", when = when.to_string()))
    }
}

/// The search for `username`'s messages, in the channel with the URL name
/// `channel` when there is one.
pub fn find_query(username: &str, channel: Option<&str>) -> String {
    match channel {
        Some(channel) => format!("from:{username} in:{channel}"),
        None => format!("from:{username}"),
    }
}

/// A small button with an icon before its label.
fn icon_button(
    id: ElementId,
    variant: ButtonVariant,
    icon: LucideIcon,
    label: SharedString,
    theme: &UiTheme,
) -> Button {
    let color = match variant {
        ButtonVariant::Default => theme.colors.primary_foreground,
        _ => theme.colors.foreground,
    };
    Button::new(id)
        .variant(variant)
        .size(ButtonSize::Sm)
        .child(glyph(icon, metrics::ICON, color, theme))
        .label(label)
}

/// "Find their messages" (#1528): a quiet button that searches for what
/// the person wrote, in the card's channel when it has one.
fn find_messages(
    id: &SharedString,
    profile: &UserProfile,
    on_close: Option<ProfileAction>,
    channel: Option<ChannelOfCard>,
    cx: &App,
) -> Option<Button> {
    if profile.own || profile.username.is_empty() {
        return None;
    }
    let find = cx.try_global::<FindMessages>()?.0.clone()?;
    let username = profile.username.clone();
    let button = icon_button(
        id!("profile.{id}.find"),
        ButtonVariant::Ghost,
        LucideIcon::Search,
        t!("profile-find-messages"),
        UiTheme::read(cx),
    );
    Some(button.on_click(move |_, window, cx| {
        let channel = channel.as_ref().and_then(|channel| channel(cx));
        if let Some(on_close) = &on_close {
            on_close(window, cx);
        }
        find(username.clone(), channel, cx)
    }))
}

gpui_kit::actions!(
    profile,
    [
        /// Open "Edit profile", from the user's own profile card.
        EditProfile,
        /// Open the custom status dialog, from the user's own profile card.
        SetStatus,
    ]
);

/// "Add to channel" as a quiet button, on the card and the pane (#212).
fn add_to_channel(id: &SharedString, on_add: ProfileAction, cx: &App) -> Button {
    icon_button(
        id!("profile.{id}.add-to-channel"),
        ButtonVariant::Ghost,
        LucideIcon::UserPlus,
        t!("profile-add-to-channel"),
        UiTheme::read(cx),
    )
    .on_click(move |_, window, cx| on_add(window, cx))
}

fn presence_color(profile: &UserProfile, theme: &UiTheme, palette: &Palette) -> Rgba {
    match profile.presence {
        Presence::Online => palette.online,
        Presence::Away => palette.away,
        Presence::Dnd => palette.dnd,
        Presence::Offline | Presence::OutOfOffice => theme.colors.muted_foreground,
    }
}

/// The copy button that last copied, for a moment: it shows a check. A
/// global rather than view state, as the card is a free function shown in
/// any window.
#[derive(Default)]
struct JustCopied(Option<SharedString>, u64);

impl Global for JustCopied {}

/// A small button that puts `text` on the clipboard (#1515).
fn copy_button(
    id: String,
    text: String,
    label: SharedString,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = UiTheme::read(cx).clone();
    let id = SharedString::from(id);
    let copied = cx
        .try_global::<JustCopied>()
        .is_some_and(|just| just.0.as_ref() == Some(&id));
    // Each copy gets a number, so an earlier copy's timer leaves a later
    // check alone.
    let tip = if copied {
        t!("profile-copied")
    } else {
        label.clone()
    };
    let key = id.clone();
    style::tipped(
        tip,
        ghost_icon(ElementId::Name(id), label)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.clone()));
                let copy = cx
                    .try_global::<JustCopied>()
                    .map_or(0, |just| just.1)
                    .wrapping_add(1);
                cx.set_global(JustCopied(Some(key.clone()), copy));
                window.refresh();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1500))
                        .await;
                    cx.update(|cx| {
                        if cx
                            .try_global::<JustCopied>()
                            .is_some_and(|just| just.1 == copy)
                        {
                            cx.set_global(JustCopied(None, copy));
                            cx.refresh_windows();
                        }
                    })
                })
                .detach();
            })
            .child(glyph(
                if copied {
                    LucideIcon::Check
                } else {
                    LucideIcon::Copy
                },
                metrics::ICON_SMALL,
                if copied {
                    theme.colors.success
                } else {
                    theme.colors.muted_foreground
                },
                &theme,
            )),
    )
}

/// The avatar with its presence dot, the name, the username and, when
/// `position` is set, the position. `surface` is what the dot's ring cuts
/// out of.
fn identity(
    id: &SharedString,
    profile: &UserProfile,
    (surface, foreground): (Rgba, Rgba),
    position: bool,
    cx: &App,
) -> Div {
    let theme = UiTheme::read(cx).clone();
    let initial = profile.display_name.to_string();
    style::row(&theme, 3.)
        .child(style::with_presence(
            crate::avatars::with_picture(
                Avatar::new(id!("profile.{id}.avatar"))
                    .size(AvatarSize::Lg)
                    .initials(initial)
                    .aria_label(profile.display_name.clone()),
                &profile.user_id,
                cx,
            ),
            40.,
            style::shown_presence(profile.presence, profile.tag),
            surface,
            cx,
        ))
        .child(
            col(&theme, 0.5)
                .min_w_0()
                .child(
                    div()
                        .text(style::TITLE, foreground, &theme)
                        .truncate()
                        .child(
                            profile
                                .full_name
                                .clone()
                                .unwrap_or_else(|| profile.display_name.clone()),
                        ),
                )
                .child(
                    style::row(&theme, 1.5)
                        .muted(&theme)
                        .child(format!("@{}", profile.username))
                        .when(!profile.username.is_empty(), |row| {
                            row.child(copy_button(
                                format!("profile.{}.copy-username", profile.user_id),
                                format!("@{}", profile.username),
                                t!("profile-copy-username"),
                                cx,
                            ))
                        })
                        .children(profile.tag.map(|tag| author_tag(tag, cx)))
                        .children(profile.role.map(|role| tag_chip(role.label(), cx))),
                )
                .children(
                    profile
                        .position
                        .clone()
                        .filter(|_| position)
                        .map(|position| div().text(style::UI, foreground, &theme).child(position)),
                ),
        )
}

/// Presence (with the custom status) and local time, one per line.
fn details(profile: &UserProfile, on_set_status: Option<ProfileAction>, cx: &App) -> Div {
    let theme = UiTheme::read(cx).clone();
    let dot = presence_color(profile, &theme, &Palette::read(cx));
    let slot = |glyph: AnyElement| {
        div()
            .w(scaled(&theme, metrics::ICON_SMALL))
            .flex()
            .justify_center()
            .child(glyph)
    };
    let foreground = theme.colors.foreground;
    let detail = |glyph: AnyElement, text: String, color: Rgba| {
        row(&theme, 2.)
            .child(slot(glyph))
            .child(div().text(style::UI, color, &theme).child(text))
    };
    col(&theme, 1.5)
        .child(
            detail(
                div()
                    .size(scaled(&theme, 8.))
                    .rounded_full()
                    .bg(dot)
                    .into_any_element(),
                crate::account::presence_label(profile.presence).to_string(),
                foreground,
            )
            .children(
                profile
                    .last_active
                    .filter(|_| crate::priority::Features::read(cx).last_active)
                    .and_then(|at| last_online(at.get(), &clock::now()))
                    .map(|label| {
                        div()
                            .text(style::UI, theme.colors.muted_foreground, &theme)
                            .child(format!("· {label}"))
                    }),
            ),
        )
        .children(profile.status.as_ref().map(|status| {
            let until = status.until_label(&clock::now(), ClockFormat::current(cx));
            row(&theme, 2.)
                .child(slot(
                    crate::custom_status::emoji(
                        &status.emoji,
                        scaled(&theme, metrics::ICON_SMALL),
                        cx,
                    )
                    .into_any_element(),
                ))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .gap(theme.space(1.5))
                        .type_style(style::UI, &theme)
                        .child(one_line(status.text.clone()).text_color(theme.colors.foreground))
                        .children(until.map(|until| {
                            div()
                                .flex_shrink_0()
                                .text_color(theme.colors.muted_foreground)
                                .child(until)
                        })),
                )
        }))
        .when_some(
            on_set_status.filter(|_| profile.own && profile.status.is_none()),
            |details, on_set_status| {
                // As the webapp's own card, which offers a status when none is set.
                details.child(
                    div()
                        .id("profile.set-status")
                        .role(Role::Button)
                        .aria_label(t!("profile-set-status"))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| on_set_status(window, cx))
                        .child(detail(
                            style::muted_icon(
                                LucideIcon::FaceSlightlySmilingPlus,
                                metrics::ICON_SMALL,
                                &theme,
                            )
                            .into_any_element(),
                            t!("profile-set-status").to_string(),
                            theme.colors.primary,
                        )),
                )
            },
        )
        .children(profile.email.clone().map(|email| {
            let address = email.clone();
            // The copy button sits beside the link, not in it, so a copy
            // does not also open the mail app.
            row(&theme, 1.)
                .child(
                    div()
                        .id("profile.email")
                        .role(Role::Link)
                        .aria_label(t!("profile-email-send", email = email.to_string()))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            crate::browser::open(&format!("mailto:{address}"), cx)
                        })
                        .child(detail(
                            style::muted_icon(LucideIcon::Mail, metrics::ICON_SMALL, &theme)
                                .into_any_element(),
                            email.to_string(),
                            foreground,
                        )),
                )
                .child(copy_button(
                    format!("profile.{}.copy-email", profile.user_id),
                    email.to_string(),
                    t!("profile-copy-email"),
                    cx,
                ))
        }))
        .children(
            profile
                .time_zone
                .as_ref()
                .and_then(|zone| {
                    let time = local_time(zone, ClockFormat::current(cx))?;
                    Some(match time_apart(zone, &clock::zone(), Timestamp::now()) {
                        Some(apart) => t!(
                            "profile-local-time-apart",
                            time = time,
                            apart = apart.to_string()
                        ),
                        None => t!("profile-local-time", time = time),
                    })
                })
                .map(|time| {
                    detail(
                        style::muted_icon(LucideIcon::Clock, metrics::ICON_SMALL, &theme)
                            .into_any_element(),
                        time.to_string(),
                        foreground,
                    )
                }),
        )
        .children(
            (!profile.own)
                .then(|| TalkedAt::line(&profile.user_id, cx))
                .flatten()
                .map(|line| {
                    detail(
                        style::muted_icon(LucideIcon::MessagesSquare, metrics::ICON_SMALL, &theme)
                            .into_any_element(),
                        line.to_string(),
                        foreground,
                    )
                }),
        )
}

/// Message and Mention, side by side; on the user's own profile, Edit
/// profile and Message, as Mattermost's card has no Mention for yourself.
fn buttons(
    id: &SharedString,
    own: bool,
    on_message: ProfileAction,
    on_mention: ProfileAction,
    cx: &App,
) -> Div {
    let theme = UiTheme::read(cx).clone();
    let button = |name: &str, variant, icon, label, action: ProfileAction| {
        icon_button(id!("profile.{id}.{name}"), variant, icon, label, &theme)
            .flex_1()
            .on_click(move |_, window, cx| action(window, cx))
    };
    let (main, other) = (ButtonVariant::Default, ButtonVariant::Outline);
    let (message, icon) = (t!("profile-message"), LucideIcon::MessageSquare);
    let pair = if own {
        let edit = t!("profile-edit-title");
        [
            button("edit", main, LucideIcon::Pencil, edit, on_mention),
            button("message", other, icon, message, on_message)
                .aria_label(t!("profile-message-yourself")),
        ]
    } else {
        let mention = t!("profile-mention");
        [
            button("message", main, icon, message, on_message),
            button("mention", other, LucideIcon::AtSign, mention, on_mention),
        ]
    };
    div()
        .flex()
        .gap(theme.space(2.))
        .pt(theme.space(1.))
        .children(pair)
}

/// A switch about this person, with its icon and label, as the profile
/// card's last rows.
fn profile_switch(
    id: SharedString,
    icon: LucideIcon,
    label: SharedString,
    checked: bool,
    on_change: impl Fn(bool, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = UiTheme::read(cx).clone();
    row(&theme, 2.)
        .child(muted_icon(icon, metrics::ICON, &theme))
        .child(div().fill_w().muted(&theme).child(label.clone()))
        .child(
            crate::ui::switch::Switch::new(ElementId::Name(id))
                .checked(checked)
                .aria_label(label)
                .on_change(move |&next, window, cx| {
                    on_change(next, cx);
                    window.refresh();
                }),
        )
}

/// "Notify me during Do not disturb" for this person (see
/// [`crate::people_lists::DndAllowed`]).
fn dnd_allow_switch(id: &SharedString, user_id: &SharedString, cx: &App) -> impl IntoElement {
    let user_id = user_id.clone();
    profile_switch(
        format!("profile.{id}.dnd-allow").into(),
        LucideIcon::BellRing,
        t!("profile-dnd-allow"),
        DndAllowed::has(&user_id, cx),
        move |allow, cx| DndAllowed::set(&user_id, allow, cx),
        cx,
    )
}

/// "Notify me about all their messages" for this person (see
/// [`crate::people_lists::Vips`]).
fn vip_switch(id: &SharedString, user_id: &SharedString, cx: &App) -> impl IntoElement {
    let user_id = user_id.clone();
    profile_switch(
        format!("profile.{id}.vip").into(),
        LucideIcon::Star,
        t!("profile-vip"),
        Vips::has(&user_id, cx),
        move |vip, cx| {
            if vip {
                set_quiet(&user_id, false, cx);
            }
            Vips::set(&user_id, vip, cx)
        },
        cx,
    )
}

/// The user's mention lists (#1761), each a chip pressed when `username`
/// is on it: a click adds or takes them off. `None` without lists.
fn mention_lists_row(id: &SharedString, username: &SharedString, cx: &App) -> Option<Div> {
    let username = username.trim().to_lowercase();
    if username.is_empty() {
        return None;
    }
    let lists = settings::get(cx).mention_lists.clone();
    if lists.is_empty() {
        return None;
    }
    let theme = UiTheme::read(cx).clone();
    Some(
        col(&theme, 1.5)
            .child(div().muted(&theme).child(t!("profile-mention-lists")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.space(1.))
                    .children(lists.into_iter().map(|list| {
                        let on = list.people.contains(&username);
                        let full = !on && list.people.len() >= MENTION_LIST_PEOPLE_MAX;
                        let (name, username) = (list.name.clone(), username.clone());
                        crate::ui::toggle::Toggle::new(id!(
                            "profile.{id}.mention-list.{}",
                            list.name
                        ))
                        .variant(crate::ui::toggle::ToggleVariant::Outline)
                        .size(crate::ui::toggle::ToggleSize::Sm)
                        .pressed(on)
                        .disabled(full)
                        .aria_label(t!("profile-mention-list", name = list.name.clone()))
                        .on_change(move |_, _, cx| set_in_list(&name, &username, !on, cx))
                        .child(format!("@{}", list.name))
                    })),
            ),
    )
}

/// Puts `username` on the mention list called `name`, or takes them off.
fn set_in_list(name: &str, username: &str, on: bool, cx: &mut App) {
    settings::change(cx, |settings| {
        if let Some(list) = settings
            .mention_lists
            .iter_mut()
            .find(|list| list.name == name)
        {
            list.people.retain(|person| person != username);
            if on && list.people.len() < MENTION_LIST_PEOPLE_MAX {
                list.people.push(username.to_string());
            }
        }
    });
}

/// One choice the user made about one person (#1887): what it is, and
/// how to take it back.
pub struct PersonChoice {
    pub label: SharedString,
    pub undo: Rc<dyn Fn(&mut App)>,
}

/// The people the user made a choice of their own about (#1887).
pub fn people_with_own_choices(cx: &App) -> Vec<String> {
    let mut people: Vec<String> = Vips::people(cx);
    people.extend(DndAllowed::people(cx));
    people.extend(OnlineWatch::people(cx));
    people.extend(hidden_users::people(cx));
    people.extend(user_notes::person_notes(cx).into_keys());
    people.extend(settings::get(cx).quiet_people.iter().cloned());
    people.sort();
    people.dedup();
    people
}

/// What the user chose about `user_id`, in the order the card offers it.
pub fn person_choices(user_id: &str, cx: &App) -> Vec<PersonChoice> {
    let id = user_id.to_string();
    let choice = |label: SharedString, undo: fn(&str, &mut App)| {
        let id = id.clone();
        PersonChoice {
            label,
            undo: Rc::new(move |cx: &mut App| undo(&id, cx)),
        }
    };
    let mut choices = Vec::new();
    if Vips::has(user_id, cx) {
        choices.push(choice(t!("prefs-people-vip"), |id, cx| {
            Vips::set(id, false, cx)
        }));
    }
    if DndAllowed::has(user_id, cx) {
        choices.push(choice(t!("prefs-people-dnd"), |id, cx| {
            DndAllowed::set(id, false, cx)
        }));
    }
    if OnlineWatch::has(user_id, cx) {
        choices.push(choice(t!("prefs-people-online"), |id, cx| {
            OnlineWatch::set(id, false, cx)
        }));
    }
    if quiet(user_id, cx) {
        choices.push(choice(t!("prefs-people-quiet"), |id, cx| {
            set_quiet(id, false, cx)
        }));
    }
    if hidden_users::hidden(user_id, cx) {
        choices.push(choice(t!("prefs-people-hidden"), |id, cx| {
            hidden_users::set(id, false, cx)
        }));
    }
    if user_notes::person_notes(cx).contains_key(user_id) {
        choices.push(choice(t!("prefs-people-note"), |id, cx| {
            user_notes::set(id, "", cx)
        }));
    }
    choices
}

/// Whether `user_id`'s channel messages don't notify on this computer
/// (#1740).
pub fn quiet(user_id: &str, cx: &App) -> bool {
    settings::get(cx)
        .quiet_people
        .iter()
        .any(|id| id == user_id)
}

/// Quiets `user_id` in channels, or not. Quieted and VIP exclude each
/// other, so quieting takes them off the VIP list.
fn set_quiet(user_id: &str, on: bool, cx: &mut App) {
    if on && Vips::has(user_id, cx) {
        Vips::set(user_id, false, cx);
    }
    settings::change(cx, |settings| {
        settings::list(&mut settings.quiet_people, user_id, on);
    });
}

/// "Don't notify me for their channel messages" (#1740).
fn quiet_switch(id: &SharedString, user_id: &SharedString, cx: &App) -> impl IntoElement {
    let user_id = user_id.clone();
    profile_switch(
        format!("profile.{id}.quiet").into(),
        LucideIcon::BellMinus,
        t!("profile-quiet"),
        quiet(&user_id, cx),
        move |on, cx| set_quiet(&user_id, on, cx),
        cx,
    )
}

/// "Notify me when they're online" for this person (see
/// [`crate::people_lists::OnlineWatch`]).
fn online_watch_switch(id: &SharedString, user_id: &SharedString, cx: &App) -> impl IntoElement {
    let user_id = user_id.clone();
    profile_switch(
        format!("profile.{id}.online-watch").into(),
        LucideIcon::Eye,
        t!("profile-online-watch"),
        OnlineWatch::has(&user_id, cx),
        move |watch, cx| OnlineWatch::set(&user_id, watch, cx),
        cx,
    )
}

/// "Hide their messages" for this person (see [`crate::hidden_users`]).
fn hide_switch(id: &SharedString, user_id: &SharedString, cx: &App) -> impl IntoElement {
    let user_id = user_id.clone();
    profile_switch(
        format!("profile.{id}.hide").into(),
        LucideIcon::EyeOff,
        t!("profile-hide"),
        hidden_users::hidden(&user_id, cx),
        move |hide, cx| hidden_users::set(&user_id, hide, cx),
        cx,
    )
}

/// The user's private note about this person, or a way to add one (see
/// [`crate::user_notes`]).
fn note_row(
    id: &SharedString,
    profile: &UserProfile,
    on_close: ProfileAction,
    cx: &App,
) -> impl IntoElement {
    let theme = UiTheme::read(cx).clone();
    let note = user_notes::note(&profile.user_id, cx);
    let user_id = profile.user_id.clone();
    let name = profile.display_name.clone();
    let label = if note.is_some() {
        t!("profile-note-edit")
    } else {
        t!("profile-note-add")
    };
    let has_note = note.is_some();
    div()
        .flex()
        .when(has_note, |row| row.items_start())
        .when(!has_note, |row| row.items_center())
        .gap(theme.space(2.))
        .child(muted_icon(LucideIcon::StickyNote, metrics::ICON, &theme))
        .child(
            col(&theme, 0.5)
                .fill_w()
                .children(note.map(|note| {
                    div()
                        .whitespace_normal()
                        .line_clamp(8)
                        .text(style::META, theme.colors.popover_foreground, &theme)
                        .child(note)
                }))
                .child(
                    div().flex().child(
                        Button::new(id!("profile.{id}.note"))
                            .variant(ButtonVariant::Link)
                            .size(ButtonSize::Sm)
                            .h_auto()
                            .px_0()
                            .aria_label(label.clone())
                            .child(label)
                            .on_click(move |_, window, cx| {
                                on_close(window, cx);
                                user_notes::edit(user_id.clone(), name.clone(), window, cx)
                            }),
                    ),
                ),
        )
}

/// The popover body for `profile`.
pub fn profile_card(
    id: &SharedString,
    profile: &UserProfile,
    actions: ProfileActions,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = UiTheme::read(cx).clone();
    let ProfileActions {
        on_message,
        on_mention,
        on_view,
        on_add_to_channel,
        on_set_status,
        on_close,
        channel,
    } = actions;
    let on_close: SharedAction = on_close.into();
    let close = || -> ProfileAction {
        let on_close = on_close.clone();
        Box::new(move |window, cx| on_close(window, cx))
    };
    let find = find_messages(id, profile, Some(close()), channel, cx);
    popover_popup(
        id!("profile.{id}"),
        t!(
            "profile-card-label",
            name = profile.display_name.to_string()
        ),
        cx,
    )
    .p(theme.space(4.))
    .gap(theme.space(3.))
    .child(identity(
        id,
        profile,
        (theme.colors.popover, theme.colors.popover_foreground),
        true,
        cx,
    ))
    .child(details(profile, on_set_status, cx))
    .children(attributes(id, profile, cx))
    .child(buttons(id, profile.own, on_message, on_mention, cx))
    .when(
        !profile.own && !profile.user_id.is_empty() && user_notes::offered(cx),
        |card| card.child(note_row(id, profile, close(), cx)),
    )
    .when(
        !profile.own && !profile.user_id.is_empty() && Vips::editable(cx),
        |card| card.child(vip_switch(id, &profile.user_id, cx)),
    )
    .when(!profile.own && !profile.user_id.is_empty(), |card| {
        card.child(quiet_switch(id, &profile.user_id, cx))
    })
    .when(
        !profile.own && !profile.user_id.is_empty() && DndAllowed::editable(cx),
        |card| card.child(dnd_allow_switch(id, &profile.user_id, cx)),
    )
    // Asked of someone not online now, or still waiting for them.
    .when(
        !profile.own
            && !profile.user_id.is_empty()
            && OnlineWatch::editable(cx)
            && (profile.presence != Presence::Online || OnlineWatch::has(&profile.user_id, cx)),
        |card| card.child(online_watch_switch(id, &profile.user_id, cx)),
    )
    .when(
        !profile.own && !profile.user_id.is_empty() && hidden_users::editable(cx),
        |card| card.child(hide_switch(id, &profile.user_id, cx)),
    )
    .when(!profile.own, |card| {
        card.children(mention_lists_row(id, &profile.username, cx))
    })
    .child(
        div()
            .flex()
            .flex_wrap()
            .gap(theme.space(2.))
            .child(
                Button::new(id!("profile.{id}.view"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .aria_label(t!("profile-view"))
                    .child(t!("profile-view"))
                    .on_click(move |_, window, cx| on_view(window, cx)),
            )
            .children(on_add_to_channel.map(|on_add| add_to_channel(id, on_add, cx)))
            .children(find),
    )
}

/// The custom profile attributes an admin defined, each its label over its
/// value, as Mattermost's card lists them; phone numbers, web addresses
/// and email addresses open.
fn attributes(id: &SharedString, profile: &UserProfile, cx: &App) -> Option<Div> {
    use matty_api::models::ProfileValueKind;
    let attributes = profile
        .attributes
        .as_ref()
        .filter(|list| !list.is_empty())?;
    let theme = UiTheme::read(cx).clone();
    Some(
        col(&theme, 2.).children(attributes.iter().enumerate().map(|(index, attribute)| {
            let link = match attribute.kind {
                _ if attribute.value.is_empty() => None,
                ProfileValueKind::Text => None,
                ProfileValueKind::Phone => Some(format!("tel:{}", attribute.value)),
                ProfileValueKind::Email => Some(format!("mailto:{}", attribute.value)),
                // Shown as text unless it is a web page.
                ProfileValueKind::Url if attribute.value.contains("://") => {
                    crate::links::opens_directly(&attribute.value).then(|| attribute.value.clone())
                }
                ProfileValueKind::Url => Some(format!("https://{}", attribute.value)),
            };
            let value = match attribute.value.as_str() {
                "" => "—".to_owned(),
                value => value.to_owned(),
            };
            col(&theme, 0.5)
                .id(id!("{id}.attribute.{index}"))
                .child(div().muted(&theme).child(attribute.label.clone()))
                .child(
                    div()
                        .text(
                            style::UI,
                            if link.is_some() {
                                theme.colors.primary
                            } else {
                                theme.colors.foreground
                            },
                            &theme,
                        )
                        .child(value),
                )
                .when_some(link, |row, link| {
                    row.role(Role::Link)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| open_field_link(link.clone().into(), cx))
                })
        })),
    )
}

/// The profile as the right pane shows it (#212): the card's contents with
/// room to breathe, and the position and time zone as labelled fields.
pub fn profile_pane(
    profile: &UserProfile,
    on_message: ProfileAction,
    on_mention: ProfileAction,
    on_add_to_channel: Option<ProfileAction>,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = UiTheme::read(cx).clone();
    let id: SharedString = format!("pane.{}", profile.user_id).into();
    let field = |label: SharedString, value: SharedString| {
        col(&theme, 0.5)
            .child(div().muted(&theme).child(label))
            .child(
                div()
                    .text(style::UI, theme.colors.foreground, &theme)
                    .child(value),
            )
    };
    col(&theme, 4.)
        .id(ElementId::Name(id.clone()))
        .size_full()
        .overflow_y_scroll()
        .p(theme.space(4.))
        .child(identity(
            &id,
            profile,
            (theme.colors.background, theme.colors.foreground),
            false,
            cx,
        ))
        .child(buttons(&id, profile.own, on_message, on_mention, cx))
        .when(on_add_to_channel.is_some() || !profile.own, |pane| {
            pane.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.space(2.))
                    .children(on_add_to_channel.map(|on_add| add_to_channel(&id, on_add, cx)))
                    .children(find_messages(&id, profile, None, None, cx)),
            )
        })
        .child(details(
            profile,
            Some(Box::new(|window, cx| {
                window.dispatch_action(Box::new(SetStatus), cx)
            })),
            cx,
        ))
        .children(attributes(&id, profile, cx))
        .child(
            col(&theme, 3.)
                .pt(theme.space(3.))
                .border_t(style::hairline())
                .border_color(theme.colors.border)
                .children(
                    profile
                        .position
                        .clone()
                        .map(|position| field(t!("profile-position"), position)),
                )
                .children(
                    profile
                        .time_zone
                        .clone()
                        .map(|zone| field(t!("profile-time-zone"), zone.replace('_', " ").into())),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2458: a page in a profile field goes through the window's link
    /// seam, which opens a page of the server in Matty and sends a website
    /// to the browser.
    #[gpui_kit::test]
    fn a_page_in_a_profile_field_takes_the_windows_seam(cx: &mut gpui_kit::TestAppContext) {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let into = seen.clone();
        cx.update(|cx| {
            crate::test_support::init(cx);
            cx.set_global(OpenLink(Some(std::rc::Rc::new(
                move |link: SharedString, _| into.borrow_mut().push(link.to_string()),
            ))));
            open_field_link("https://chat.example.com/matty/pl/p2".into(), cx);
            open_field_link("https://example.com/a/page".into(), cx);
        });
        assert_eq!(
            *seen.borrow(),
            [
                "https://chat.example.com/matty/pl/p2",
                "https://example.com/a/page"
            ]
        );
    }

    #[test]
    fn a_members_clock_shows_only_where_it_differs() {
        let at: jiff::Timestamp = "2026-12-10T04:00:00Z".parse().unwrap_or_default();
        let utc = jiff::tz::TimeZone::UTC;
        assert_eq!(clock_elsewhere("Etc/UTC", &utc, at), None);
        // 09:30 in Kolkata, a working hour.
        assert_eq!(
            clock_elsewhere("Asia/Kolkata", &utc, at),
            Some((9 * 60 + 30, false))
        );
        // 20:00 the evening before in Los Angeles.
        assert_eq!(
            clock_elsewhere("America/Los_Angeles", &utc, at).map(|(minutes, _)| minutes),
            Some(20 * 60)
        );
        assert_eq!(clock_elsewhere("Nowhere/Atlantis", &utc, at), None);
    }

    #[test]
    fn work_hours_overlap_on_the_viewers_clock() {
        // Berlin (+60) and Kolkata (+330): 09:00 to 12:30 in Berlin.
        assert_eq!(work_overlap(&[60, 330], 60), Some((9 * 60, 12 * 60 + 30)));
        // The same on a UTC clock.
        assert_eq!(work_overlap(&[60, 330], 0), Some((8 * 60, 11 * 60 + 30)));
        // New York (-300) and Tokyo (+540) never share a working hour.
        assert_eq!(work_overlap(&[-300, 540], 0), None);
        // Los Angeles (-480) and Sydney (+660): 14:00 to 17:00 in LA,
        // across UTC midnight.
        assert_eq!(work_overlap(&[-480, 660], -480), Some((14 * 60, 17 * 60)));
    }

    #[test]
    fn local_times_group_people_by_clock() {
        let person = |zone: Option<&str>, tag| UserProfile {
            user_id: "u".into(),
            username: "u".into(),
            display_name: "u".into(),
            presence: crate::sidebar::Presence::Offline,
            time_zone: zone.map(Into::into),
            tag,
            ..Default::default()
        };
        let people = [
            person(Some("Europe/Berlin"), None),
            person(Some("Europe/Paris"), None),
            person(Some("Asia/Kolkata"), None),
            person(Some("Asia/Kolkata"), Some(AuthorTag::Bot)),
            person(None, None),
        ];
        // 12:00 UTC on a winter day: 13:00 in Berlin and Paris, 17:30 in
        // Kolkata.
        let at: jiff::Timestamp = "2026-12-09T12:00:00Z".parse().unwrap_or_default();
        assert_eq!(
            channel_clock_summary(&people, at, &TimeZone::UTC).0,
            vec![
                LocalTime {
                    minutes: 13 * 60,
                    people: 2,
                    late: false
                },
                LocalTime {
                    minutes: 17 * 60 + 30,
                    people: 1,
                    late: false
                },
            ]
        );
    }

    #[test]
    fn finding_messages_names_the_person_and_channel() {
        assert_eq!(
            find_query("ada", Some("town-square")),
            "from:ada in:town-square"
        );
        assert_eq!(find_query("ada", None), "from:ada");
    }

    #[test]
    fn bots_guests_and_remote_people_are_tagged() {
        let user = |is_bot: bool, roles: &str| matty_api::models::User {
            is_bot,
            roles: roles.into(),
            ..Default::default()
        };
        assert_eq!(
            AuthorTag::of(&user(true, "system_user")),
            Some(AuthorTag::Bot)
        );
        assert_eq!(
            AuthorTag::of(&user(false, "system_guest")),
            Some(AuthorTag::Guest)
        );
        assert_eq!(
            AuthorTag::of(&user(false, "system_user system_admin")),
            None
        );
        let remote = matty_api::models::User {
            remote_id: "other-server".into(),
            ..user(false, "system_user")
        };
        assert_eq!(AuthorTag::of(&remote), Some(AuthorTag::Remote));
        assert_eq!(AuthorTag::shown(&user(false, "system_guest"), false), None);
        assert_eq!(
            AuthorTag::shown(&user(true, "system_user"), false),
            Some(AuthorTag::Bot)
        );
    }

    #[test]
    fn the_device_zone_is_sent_unless_one_was_picked() {
        let props = |auto: &str, automatic: &str| {
            HashMap::from([
                ("useAutomaticTimezone".to_string(), auto.to_string()),
                ("automaticTimezone".to_string(), automatic.to_string()),
                ("manualTimezone".to_string(), "Asia/Tokyo".to_string()),
            ])
        };
        assert_eq!(
            automatic_zone_update(&props("true", "Europe/Berlin"), "Europe/Berlin"),
            None
        );
        assert_eq!(
            automatic_zone_update(&props("false", ""), "Europe/Berlin"),
            None
        );
        let next = automatic_zone_update(&props("true", "Europe/Berlin"), "Asia/Kolkata").unwrap();
        assert_eq!(next["automaticTimezone"], "Asia/Kolkata");
        assert_eq!(next["manualTimezone"], "Asia/Tokyo");
        let next = automatic_zone_update(&HashMap::new(), "Asia/Kolkata").unwrap();
        assert_eq!(next["useAutomaticTimezone"], "true");
        assert!(zones().contains(&"Europe/Berlin"));
    }

    #[test]
    fn the_zone_is_the_one_the_user_chose() {
        let props = |auto: &str, automatic: &str, manual: &str| {
            HashMap::from([
                ("useAutomaticTimezone".to_string(), auto.to_string()),
                ("automaticTimezone".to_string(), automatic.to_string()),
                ("manualTimezone".to_string(), manual.to_string()),
            ])
        };
        assert_eq!(
            time_zone(&props("true", "Europe/Berlin", "Asia/Tokyo")).as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(
            time_zone(&props("false", "Europe/Berlin", "Asia/Tokyo")).as_deref(),
            Some("Asia/Tokyo")
        );
        assert_eq!(time_zone(&props("false", "Europe/Berlin", "")), None);
        assert_eq!(time_zone(&HashMap::new()), None);
    }

    #[test]
    fn last_online_reads_like_mattermost() {
        let now: jiff::Zoned = "2026-11-23T09:00:00+00:00[UTC]".parse().unwrap();
        let at = |minutes: i64| now.timestamp().as_millisecond() - minutes * 60 * 1000;
        let label = |minutes| last_online(at(minutes), &now).map(|label| label.to_string());
        assert_eq!(label(0), None, "nothing within the last minute");
        assert_eq!(label(5).as_deref(), Some("Last online 5 min ago"));
        assert_eq!(label(3 * 60 + 10).as_deref(), Some("Last online 3 hr ago"));
        assert_eq!(label(30 * 60).as_deref(), Some("Last online yesterday"));
        assert_eq!(
            label(3 * 24 * 60).as_deref(),
            Some("Last online November 20")
        );
        assert_eq!(
            label(400 * 24 * 60).as_deref(),
            Some("Last online October 19, 2025")
        );
        crate::clock::set_date_style(crate::clock::DateStyle::DayFirst);
        assert_eq!(
            label(3 * 24 * 60).as_deref(),
            Some("Last online 20 November")
        );
    }

    #[test]
    fn their_clock_shows_only_a_different_time() {
        let at: jiff::Timestamp = "2026-07-01T09:05:00Z".parse().unwrap();
        let viewer = jiff::tz::TimeZone::get("Europe/London").unwrap();
        assert_eq!(
            their_clock("America/New_York", &viewer, at, ClockFormat::TwentyFourHour).as_deref(),
            Some("05:05")
        );
        // Lisbon keeps London's summer time.
        assert_eq!(
            their_clock("Europe/Lisbon", &viewer, at, ClockFormat::TwentyFourHour),
            None
        );
        assert_eq!(
            their_clock("Nowhere/Else", &viewer, at, ClockFormat::TwentyFourHour),
            None
        );
    }

    #[test]
    fn local_time_follows_the_clock_setting() {
        let time = local_time("UTC", ClockFormat::TwentyFourHour).unwrap();
        assert_eq!(time.len(), 5, "{time}");
        let time = local_time("UTC", ClockFormat::TwelveHour).unwrap();
        assert!(time.ends_with("AM") || time.ends_with("PM"), "{time}");
        assert_eq!(local_time("Not/AZone", ClockFormat::TwentyFourHour), None);
    }

    #[test]
    fn time_apart_reads_like_mattermost() {
        let utc = jiff::tz::TimeZone::UTC;
        let at = jiff::Timestamp::from_second(1_790_000_000).unwrap();
        let apart = |zone| time_apart(zone, &utc, at).map(|apart| apart.to_string());
        assert_eq!(apart("Asia/Kolkata").as_deref(), Some("5.5 hr ahead"));
        assert_eq!(apart("Asia/Kathmandu").as_deref(), Some("5.75 hr ahead"));
        assert_eq!(apart("America/Chicago").as_deref(), Some("5 hr behind"));
        assert_eq!(apart("Etc/UTC"), None, "same clock");
        assert_eq!(apart("Not/AZone"), None);
    }
}
