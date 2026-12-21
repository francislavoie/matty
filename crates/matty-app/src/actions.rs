//! Every action from PLAN §4.4 and its key bindings.
//!
//! Each action's doc comment names where its binding comes from: (MM) is
//! Mattermost's published shortcut, (Slack) a Slack convention, (Matty) our
//! own addition. Settings > Keyboard (`Cmd+/`) lists them all.

use gpui_kit::{Action, App, KeyBinding, Keystroke, OperatingSystem, SharedString};
use std::sync::Mutex;

use crate::i18n;
use crate::settings::SendKey;
use crate::ui::kbd::format_shortcut;
use gpui_icons::LucideIcon;

gpui_kit::actions!(
    matty,
    [
        /// Open the quick switcher. (MM)
        QuickSwitcher,
        /// Run any command by name. (VS Code, Slack)
        CommandPalette,
        /// Open the direct messages menu. (MM)
        DirectMessagesMenu,
        /// Browse the team's channels. (Matty)
        BrowseChannels,
        /// Create a channel. (Matty)
        CreateChannel,
        /// Open search. (MM)
        Search,
        /// Focus search when focus is not in a text field. (Slack)
        FocusSearch,
        /// Find text in the open channel's loaded messages. (Matty)
        FindInChannel,
        /// Go to the previous channel in the sidebar. (MM)
        PreviousChannel,
        /// Go to the next channel in the sidebar. (MM)
        NextChannel,
        /// Go to the previous team on the rail. (MM)
        PreviousTeam,
        /// Go to the next team on the rail. (MM)
        NextTeam,
        /// Go to the previous unread channel. (MM)
        PreviousUnreadChannel,
        /// Go to the next unread channel. (MM)
        NextUnreadChannel,
        /// Go back in channel history. (MM)
        HistoryBack,
        /// Go forward in channel history. (MM)
        HistoryForward,
        /// Show only unread channels in the sidebar. (MM)
        UnreadsFilter,
        /// Show channel info in the right pane. (MM)
        ChannelInfo,
        /// Open or close the right pane. (MM)
        ToggleRightPane,
        /// Expand the right pane. (MM)
        ExpandRightPane,
        /// Show recent mentions. (MM)
        RecentMentions,
        /// Show the first unread messages of every unread channel. (Slack)
        AllUnreads,
        /// Show saved messages. (Matty)
        SavedMessages,
        /// Write a note to your own direct message without leaving. (Matty)
        NoteToSelf,
        /// Pick files to upload to the current channel. (MM)
        UploadFiles,
        /// Edit your last message, from an empty composer. (MM)
        EditLastMessage,
        /// Undo the edit just saved, from an empty composer, while its Undo
        /// shows. (Matty)
        UndoEdit,
        /// Reply to the last message, from an empty composer. (MM)
        ReplyToLastMessage,
        /// Bring back an older sent message in the composer. (MM)
        PreviousSentMessage,
        /// Bring back a newer sent message in the composer. (MM)
        NextSentMessage,
        /// React to the last message. (MM)
        ReactToLastMessage,
        /// Open the highlighted quick switcher result in a new window. (Slack)
        OpenResultInNewWindow,
        /// Open the highlighted quick switcher result in split view. (Matty)
        OpenResultInSplit,
        /// Scroll to your own newest message in the channel. (Slack)
        GoToMyLastMessage,
        /// Scroll back to the "New messages" line. (Slack)
        JumpToNewMessages,
        /// Wrap the composer selection in bold. (MM)
        FormatBold,
        /// Wrap the composer selection in italics. (MM)
        FormatItalic,
        /// Turn the composer selection into a link. (MM)
        InsertLink,
        /// Wrap the composer selection in strikethrough. (Slack)
        FormatStrike,
        /// Show the message as it will post, above the composer. (MM)
        TogglePreview,
        /// Paste the clipboard as it was copied, with no link, table or code
        /// block made from it. (Slack)
        PastePlainText,
        /// Paste the clipboard as a quote, each line after `> `, on lines
        /// of its own.
        PasteAsQuote,
        /// Wrap the composer selection in inline code. (Slack)
        FormatCode,
        /// Fence the composer selection as a code block. (MM)
        FormatCodeBlock,
        /// Quote the composer's selected lines. (MM)
        FormatQuote,
        /// Make the composer's selected lines a bulleted list. (MM)
        FormatBullets,
        /// Make the composer's selected lines a numbered list. (MM)
        FormatNumbers,
        /// Open or close the composer's emoji and GIF picker. (MM)
        ToggleEmojiPicker,
        /// Show or hide the composer's formatting bar. (MM)
        ToggleFormatting,
        /// Focus the composer. (MM)
        FocusComposer,
        /// Mark the current channel read. (Matty, from Slack)
        MarkChannelRead,
        /// Mark every channel read. (Matty, from Slack)
        MarkAllRead,
        /// Show or hide the sidebar. (Slack)
        ToggleSidebar,
        /// Hide the sidebar and the right pane together, and bring back what
        /// was open. (Matty)
        ToggleFocusMode,
        /// Close the right pane. (MM)
        CloseRightPane,
        /// Return to the current server from Add server. (Matty)
        CancelAddServer,
        /// Open again the thread last closed or replaced in the right
        /// pane. (Matty, from browsers' Reopen closed tab)
        ReopenThread,
        /// Zoom in. (Matty)
        ZoomIn,
        /// Zoom out. (Matty)
        ZoomOut,
        /// Reset the zoom level. (Matty)
        ResetZoom,
        /// Enter or leave full screen. (MM desktop)
        ToggleFullScreen,
        /// Switch between light and dark. (MM desktop)
        ToggleDarkMode,
        /// Open Settings. (Matty)
        OpenSettings,
        /// Show the keyboard shortcut sheet. (MM)
        ShowShortcuts,
        /// Open the current channel, or the thread in the right pane, in a
        /// window of its own. (Matty, #222)
        OpenInNewWindow,
        /// Close a channel or thread window. (Matty, #222)
        CloseWindow,
        /// Open a channel beside the current one in split view. (Matty, #222)
        OpenInSplitView,
        /// Move focus to split view's other pane. (Matty, #222)
        FocusOtherPane,
        /// Swap split view's two channels. (Matty, #222)
        SwapPanes,
        /// Close split view's focused pane; the other fills the window.
        /// (Matty, #222)
        ClosePane,
        /// Mute or unmute in a call, from any window. (MM)
        ToggleCallMute,
        /// Start a call in the channel, or join the one in it. (MM)
        StartOrJoinCall,
        /// Leave the call. (MM)
        LeaveCall,
    ]
);

gpui_kit::actions!(
    matty,
    [
        /// Show Threads. (Gmail and GitHub, as the four below; #2136)
        GoToThreads,
        /// Show Drafts.
        GoToDrafts,
        /// Show recent mentions.
        GoToMentions,
        /// Show saved messages.
        GoToSaved,
        /// Show all unreads.
        GoToUnreads,
        /// G alone, before the letter that says where. Nothing handles it:
        /// see [`bind`].
        GoTo,
    ]
);

gpui_kit::actions!(
    matty,
    [
        /// Add another server and sign in to it. (Matty, #206)
        AddServer,
        /// Switch to the nth saved server, 1 to 9. (Slack)
        SwitchServer1,
        SwitchServer2,
        SwitchServer3,
        SwitchServer4,
        SwitchServer5,
        SwitchServer6,
        SwitchServer7,
        SwitchServer8,
        SwitchServer9,
        /// Switch to the saved server above the current one, wrapping
        /// around. (MM desktop)
        PreviousServer,
        /// Switch to the saved server below the current one, wrapping
        /// around. (MM desktop)
        NextServer,
    ]
);

gpui_kit::actions!(
    matty,
    [
        /// Switch to the nth team on the rail, 1 to 9. (MM)
        SwitchTeam1,
        SwitchTeam2,
        SwitchTeam3,
        SwitchTeam4,
        SwitchTeam5,
        SwitchTeam6,
        SwitchTeam7,
        SwitchTeam8,
        SwitchTeam9,
    ]
);

/// Which platform a binding table is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Other,
}

impl Platform {
    /// The platform whose keymap Matty uses. Native builds know it at
    /// compile time; in a browser it is the visitor's OS, so a Mac browser
    /// gets the Cmd keymap and hints like the desktop app.
    pub fn current() -> Self {
        #[cfg(target_family = "wasm")]
        {
            thread_local! {
                static CURRENT: Platform = Platform::from_browser();
            }
            CURRENT.with(|platform| *platform)
        }
        #[cfg(not(target_family = "wasm"))]
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }

    /// Reads the OS from the browser the way GPUI's web platform does, so
    /// the keymap agrees with the modifiers GPUI reports: Macs, and iPads
    /// and iPhones with a keyboard, use Cmd.
    #[cfg(target_family = "wasm")]
    fn from_browser() -> Self {
        let Some(navigator) = web_sys::window().map(|window| window.navigator()) else {
            return Self::Other;
        };
        let user_agent = navigator.user_agent().unwrap_or_default();
        #[allow(deprecated)]
        let platform = navigator.platform().unwrap_or_default();
        Self::from_user_agent(&user_agent, &platform)
    }

    /// Whether a browser with this user agent and `navigator.platform` runs
    /// on an Apple OS whose shortcuts use Cmd.
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
    fn from_user_agent(user_agent: &str, platform: &str) -> Self {
        let apple = ["Mac", "iPhone", "iPad", "iPod"];
        if user_agent.contains("Android") {
            Self::Other
        } else if apple
            .iter()
            .any(|name| platform.contains(name) || user_agent.contains(name))
        {
            Self::MacOs
        } else {
            Self::Other
        }
    }

    /// The operating system gpuicn formats shortcuts for.
    pub fn os(self) -> OperatingSystem {
        match self {
            Self::MacOs => OperatingSystem::Mac,
            Self::Other => OperatingSystem::Linux,
        }
    }
}

/// One row of the keymap: an action, its label in the shortcut sheet, the
/// key context it applies in, and its keystrokes on macOS and elsewhere.
pub struct Binding {
    pub label: &'static str,
    pub action: fn() -> Box<dyn Action>,
    bind: fn(&'static str, Option<&'static str>) -> KeyBinding,
    pub context: Option<&'static str>,
    pub macos: &'static str,
    pub other: &'static str,
}

/// Where Settings > Keyboard lists a binding (#732).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyGroup {
    Navigation,
    /// G, then a letter, while `Settings::go_to_keys` is on (#2136).
    GoTo,
    Messages,
    TeamsAndServers,
    Window,
}

impl Binding {
    /// The Keyboard page's group for this binding.
    pub fn group(&self) -> KeyGroup {
        match self.label {
            "Quick switcher"
            | "Command palette"
            | "Direct messages"
            | "Browse channels"
            | "Create channel"
            | "Search"
            | "Focus search"
            | "Find in channel"
            | "Previous channel"
            | "Next channel"
            | "Previous unread channel"
            | "Next unread channel"
            | "Back"
            | "Forward"
            | "Unreads filter"
            | "Channel info"
            | "Recent mentions"
            | "All unreads"
            | "Saved messages"
            | "Note to self"
            | "Reopen closed thread" => KeyGroup::Navigation,
            "Go to Threads"
            | "Go to Drafts"
            | "Go to mentions"
            | "Go to saved messages"
            | "Go to unreads" => KeyGroup::GoTo,
            "Previous team" | "Next team" | "Previous server" | "Next server" => {
                KeyGroup::TeamsAndServers
            }
            "Upload files"
            | "Bold"
            | "Preview message"
            | "Italic"
            | "Paste as plain text"
            | "Paste as quote"
            | "Link"
            | "Strikethrough"
            | "Inline code"
            | "Code block"
            | "Quote"
            | "Bulleted list"
            | "Numbered list"
            | "Emoji picker"
            | "Formatting bar"
            | "Edit last message"
            | "Undo edit"
            | "Reply to last message"
            | "Previous sent message"
            | "Next sent message"
            | "React to last message"
            | "Open result in new window"
            | "Open result in split view"
            | "Go to my last message"
            | "Jump to new messages"
            | "Focus composer"
            | "Mark channel read"
            | "Mark all read" => KeyGroup::Messages,
            _ => KeyGroup::Window,
        }
    }
}

/// The Fluent id of a keymap or message-key label: `prefix`, then the
/// English label in kebab case, such as `keymap-quick-switcher`.
fn label_id(prefix: &str, label: &str) -> String {
    format!("{prefix}-{}", label.to_lowercase().replace(' ', "-"))
}

/// What the shortcuts sheet calls the message key labelled `label` in
/// [`MESSAGE_KEYS`], in the user's language.
pub fn message_key_name(label: &str) -> SharedString {
    i18n::text(&label_id("message-key", label), &[])
}

impl Binding {
    /// The row's name in the user's language, for the menu and the
    /// shortcuts sheet. `label` stays the English key that finds the row.
    pub fn name(&self) -> SharedString {
        i18n::text(&label_id("keymap", self.label), &[])
    }

    pub fn keys(&self, platform: Platform) -> &'static str {
        match platform {
            Platform::MacOs => self.macos,
            Platform::Other => self.other,
        }
    }
}

/// The keystrokes bound to the row labelled `label`, formatted for this
/// platform (`⌘⇧I` on macOS, `Ctrl+Shift+I` elsewhere), or `None` when the
/// keymap has no such row.
pub fn shortcut_for(label: &str) -> Option<SharedString> {
    keys_for(label).map(|keys| format_shortcut(keys, Platform::current().os()))
}

/// The command palette's icon for the row labelled `label` (#2170).
pub fn palette_icon(label: &str) -> Option<LucideIcon> {
    // A table rather than a match: smaller in the web build.
    PALETTE_ICONS
        .iter()
        .find(|(row, _)| *row == label)
        .map(|(_, icon)| *icon)
}

/// [`palette_icon`]'s rows: a keymap label and its icon.
const PALETTE_ICONS: &[(&str, LucideIcon)] = &[
    ("Quick switcher", LucideIcon::Command),
    ("Direct messages", LucideIcon::MessageSquarePlus),
    ("Browse channels", LucideIcon::Hash),
    ("Create channel", LucideIcon::Plus),
    ("Search", LucideIcon::TextSearch),
    ("Focus search", LucideIcon::Search),
    ("Find in channel", LucideIcon::ScanSearch),
    ("Previous channel", LucideIcon::ChevronUp),
    ("Previous team", LucideIcon::ChevronUp),
    ("Previous server", LucideIcon::ChevronUp),
    ("Next channel", LucideIcon::ChevronDown),
    ("Next team", LucideIcon::ChevronDown),
    ("Next server", LucideIcon::ChevronDown),
    ("Previous unread channel", LucideIcon::ChevronsUp),
    ("Next unread channel", LucideIcon::ChevronsDown),
    ("Back", LucideIcon::ArrowLeft),
    ("Forward", LucideIcon::ArrowRight),
    ("Unreads filter", LucideIcon::ListFilter),
    ("Channel info", LucideIcon::Info),
    ("Toggle right pane", LucideIcon::PanelRight),
    ("Expand right pane", LucideIcon::Maximize2),
    ("Recent mentions", LucideIcon::AtSign),
    ("All unreads", LucideIcon::Inbox),
    ("Saved messages", LucideIcon::Bookmark),
    ("Note to self", LucideIcon::NotebookPen),
    ("Upload files", LucideIcon::Paperclip),
    ("Bold", LucideIcon::Type),
    ("Italic", LucideIcon::Type),
    ("Strikethrough", LucideIcon::Type),
    ("Formatting bar", LucideIcon::Type),
    ("Preview message", LucideIcon::Eye),
    ("Paste as plain text", LucideIcon::ClipboardPaste),
    ("Paste as quote", LucideIcon::TextQuote),
    ("Quote", LucideIcon::TextQuote),
    ("Mute in a call", LucideIcon::Mic),
    ("Start or join a call", LucideIcon::Phone),
    ("Link", LucideIcon::Link),
    ("Inline code", LucideIcon::Code),
    ("Code block", LucideIcon::SquareCode),
    ("Bulleted list", LucideIcon::List),
    ("Numbered list", LucideIcon::ListOrdered),
    ("Emoji picker", LucideIcon::Sticker),
    ("React to last message", LucideIcon::Sticker),
    ("Edit last message", LucideIcon::Pencil),
    ("Undo edit", LucideIcon::Undo2),
    ("Reply to last message", LucideIcon::Reply),
    ("Previous sent message", LucideIcon::ArrowUpDown),
    ("Next sent message", LucideIcon::ArrowUpDown),
    ("Open result in new window", LucideIcon::ExternalLink),
    ("Open in new window", LucideIcon::ExternalLink),
    ("Open result in split view", LucideIcon::Columns2),
    ("Open in split view", LucideIcon::Columns2),
    ("Go to my last message", LucideIcon::MessageSquareReply),
    ("Jump to new messages", LucideIcon::ArrowDownToLine),
    ("Focus composer", LucideIcon::SquarePen),
    ("Mark all read", LucideIcon::CheckCheck),
    ("Toggle sidebar", LucideIcon::PanelLeft),
    ("Focus mode", LucideIcon::Focus),
    ("Reopen closed thread", LucideIcon::RotateCcw),
    ("Zoom in", LucideIcon::ZoomIn),
    ("Zoom out", LucideIcon::ZoomOut),
    ("Reset zoom", LucideIcon::RefreshCw),
    ("Toggle full screen", LucideIcon::Maximize),
    ("Toggle dark mode", LucideIcon::Moon),
    ("Settings", LucideIcon::Settings),
    ("Keyboard shortcuts", LucideIcon::Keyboard),
    ("Close window", LucideIcon::X),
    ("Close pane", LucideIcon::X),
    ("Focus other pane", LucideIcon::ArrowLeftRight),
    ("Swap panes", LucideIcon::ArrowLeftRight),
    ("Quit Matty", LucideIcon::Power),
];

/// The keys bound to the row labelled `label` on this platform, written
/// as a binding (`ctrl-,`) for a menu item to show, or `None` when the
/// keymap has no such row or the browser keeps its keys.
pub fn keys_for(label: &str) -> Option<&'static str> {
    let platform = Platform::current();
    bindings()
        .into_iter()
        .find(|row| row.label == label)
        .map(|row| row.keys(platform))
        .filter(|keys| !browser_keeps(keys))
}

/// Whether the browser Matty runs in keeps `keys` for itself, so the page
/// never sees them and Matty should not offer them (#905): new window, new
/// tab, close tab, and switching tabs by number. An installed web app's own
/// window (`display-mode: standalone`) gets them back. Always false in the
/// desktop app.
pub fn browser_keeps(keys: &str) -> bool {
    #[cfg(target_family = "wasm")]
    {
        thread_local! {
            static STANDALONE: bool = web_sys::window()
                .and_then(|window| window.match_media("(display-mode: standalone)").ok().flatten())
                .is_some_and(|query| query.matches());
        }
        !STANDALONE.with(|standalone| *standalone) && kept_by_browsers(keys)
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = keys;
        false
    }
}

/// Whether the shortcut labelled `label` opens a window of its own, which
/// a browser tab and a phone cannot ([`crate::popout::available`]).
pub fn opens_a_window(label: &str) -> bool {
    // i18n-ignore: keymap labels
    matches!(
        label,
        "Open in new window" | "Open result in new window" | "Open thread in new window"
    )
}

/// The keys browsers keep in a tab: Cmd or Ctrl with W, N, T, Shift+N,
/// Shift+T, Shift+W, or a digit 1 to 9, and Ctrl+Tab or Ctrl+Shift+Tab.
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
fn kept_by_browsers(keys: &str) -> bool {
    let Some(rest) = keys
        .strip_prefix("cmd-")
        .or_else(|| keys.strip_prefix("ctrl-"))
    else {
        return false;
    };
    if matches!(keys, "ctrl-tab" | "ctrl-shift-tab") {
        return true;
    }
    matches!(rest, "w" | "n" | "t" | "shift-n" | "shift-t" | "shift-w")
        || matches!(rest.as_bytes(), [b'1'..=b'9'])
}

/// `macos` or `other`, whichever this platform uses, formatted like
/// [`shortcut_for`]; for keys the composer handles outside the keymap.
pub fn format_keys(macos: &str, other: &str) -> SharedString {
    let platform = Platform::current();
    let keys = match platform {
        Platform::MacOs => macos,
        Platform::Other => other,
    };
    format_shortcut(keys, platform.os())
}

/// Tooltip text for the send button: `label` and the key that sends.
pub fn send_tooltip(label: &str, send_on: SendKey) -> SharedString {
    let keys = match send_on {
        SendKey::Enter | SendKey::CodeBlocks => format_keys("enter", "enter"),
        SendKey::ModEnter => format_keys("cmd-enter", "ctrl-enter"),
    };
    format!("{label}  {keys}").into()
}

/// Tooltip text for an icon-only control (DESIGN.md §5): `label`, followed
/// by the shortcut of the keymap row labelled `binding` when there is one.
pub fn tooltip_text(label: &str, binding: &str) -> SharedString {
    match shortcut_for(binding) {
        Some(keys) => format!("{label}  {keys}").into(),
        None => label.to_string().into(),
    }
}

/// Single keys on a selected message (Shift+Tab from the composer, then
/// Up and Down), for the shortcut sheet (#213). The channel and the thread
/// pane handle them in their `selection_key`.
pub const MESSAGE_KEYS: [(&str, &str); 20] = [
    ("R", "Reply in thread"),
    ("Shift+R", "Open thread in new window"),
    ("E", "Edit your message"),
    ("Delete", "Delete your message"),
    ("+", "Add reaction"),
    ("F", "Forward"),
    ("T", "Follow or unfollow thread"),
    ("U", "Mark as unread"),
    ("Shift+U", "Mark as read up to here"),
    ("S", "Save or unsave"),
    ("P", "Pin or unpin"),
    ("C", "Copy text"),
    ("L", "Copy link"),
    ("O", "Open link"),
    ("W", "Remind me if no reply"),
    ("Q", "Quote"),
    ("H", "Hide message"),
    ("Enter", "View images"),
    ("Shift+F10", "Open its menu"),
    // From the composer, which has the newest one picked.
    (
        "Shift+Tab",
        "Select the newest message from the message box",
    ),
];

pub const MAIN_WINDOW: &str = "MainWindow";
/// [`MAIN_WINDOW`] at the depth of whatever has focus inside the window:
/// `Nowhere` is a context nothing sets. Window shortcuts are bound here a
/// second time, see [`bind`].
pub const MAIN_WINDOW_ANYWHERE: &str = "MainWindow > !Nowhere";
/// The main window with focus outside any text field.
pub const NOT_TYPING: &str = "MainWindow && !Input";
/// On the main window while the go-to keys are off (`Settings::go_to_keys`),
/// so that turning them on or off needs no new keymap.
pub const GO_TO_OFF: &str = "GoToOff";
/// Where G and a letter go somewhere (#2136): the main window with focus on
/// nothing that takes letters itself. A text field types them, a menu, a
/// list of choices and an emoji grid find the row they start, and behind a
/// dialog nothing should move.
pub const GO_TO: &str = "MainWindow && !GoToOff && !Input && !GpuicnDismiss && !Dialog \
    && !PopoverContent && !Select && !Combobox && !TimeField && !GpuicnOtp && !EmojiPicker \
    && !GifPicker && !Settings";
/// A reorderable list: the sidebar's, or the rail's servers (#206). With
/// focus in it, Alt+Shift+Up and Down move the focused row or category
/// instead of walking unreads.
pub const SIDEBAR_SORTABLE: &str = "SidebarSortable";
pub const CHANNEL_VIEW: &str = "ChannelView";
pub const ADD_SERVER: &str = "AddServer";
pub const RIGHT_PANE: &str = "RightPane";
pub const COMPOSER: &str = "Composer";
/// The quick switcher's field: deep as the toolkit's Combobox, whose
/// Ctrl/Cmd+Enter would otherwise confirm the row as Enter does.
pub const SWITCHER: &str = "Switcher > Combobox";
pub const COMPOSER_EMPTY: &str = "Composer && empty";
/// A message's edit box, laid out as the composer.
pub const EDIT_BOX: &str = "EditBox";
/// The composer or an edit box: both have the formatting bar.
pub const COMPOSER_OR_EDIT: &str = "Composer || EditBox";
/// A channel or thread in a window of its own (#222).
pub const POP_OUT: &str = "PopOut";
/// Split view's second pane, in the main window (#222).
pub const SPLIT_PANE: &str = "SplitPane";
/// The Settings window, or the overlay on the web (#732).
pub const SETTINGS: &str = "Settings";

macro_rules! row {
    ($label:literal, $action:ident, $context:expr, $mac:literal, $other:literal) => {
        Binding {
            label: $label,
            action: || Box::new($action),
            bind: |keys, context| KeyBinding::new(keys, $action, context),
            context: $context,
            macos: $mac,
            other: $other,
        }
    };
}

/// The PLAN §4.4 table. Cmd on macOS, Ctrl elsewhere, unless noted.
pub fn bindings() -> Vec<Binding> {
    let main = Some(MAIN_WINDOW);
    let mut rows = vec![
        row!("Quick switcher", QuickSwitcher, main, "cmd-k", "ctrl-k"),
        row!(
            "Command palette",
            CommandPalette,
            main,
            "cmd-shift-p",
            "ctrl-shift-p"
        ),
        row!(
            "Direct messages",
            DirectMessagesMenu,
            main,
            "cmd-shift-k",
            "ctrl-shift-k"
        ),
        row!(
            "Browse channels",
            BrowseChannels,
            main,
            "cmd-shift-j",
            "ctrl-shift-j"
        ),
        row!(
            "Create channel",
            CreateChannel,
            main,
            "cmd-shift-n",
            "ctrl-shift-n"
        ),
        row!("Search", Search, main, "cmd-shift-f", "ctrl-shift-f"),
        row!(
            "Focus search",
            FocusSearch,
            Some(NOT_TYPING),
            "cmd-f",
            "ctrl-f"
        ),
        row!(
            "Find in channel",
            FindInChannel,
            main,
            "cmd-alt-f",
            "ctrl-alt-f"
        ),
        row!(
            "Previous channel",
            PreviousChannel,
            main,
            "alt-up",
            "alt-up"
        ),
        row!("Next channel", NextChannel, main, "alt-down", "alt-down"),
        row!(
            "Previous team",
            PreviousTeam,
            main,
            "cmd-alt-up",
            "ctrl-alt-up"
        ),
        row!("Next team", NextTeam, main, "cmd-alt-down", "ctrl-alt-down"),
        // Ctrl+Tab on every platform, as in the Mattermost desktop app.
        row!(
            "Previous server",
            PreviousServer,
            main,
            "ctrl-shift-tab",
            "ctrl-shift-tab"
        ),
        row!("Next server", NextServer, main, "ctrl-tab", "ctrl-tab"),
        row!(
            "Previous unread channel",
            PreviousUnreadChannel,
            Some("MainWindow && !SidebarSortable"),
            "alt-shift-up",
            "alt-shift-up"
        ),
        row!(
            "Next unread channel",
            NextUnreadChannel,
            Some("MainWindow && !SidebarSortable"),
            "alt-shift-down",
            "alt-shift-down"
        ),
        row!("Back", HistoryBack, main, "cmd-[", "alt-left"),
        row!("Forward", HistoryForward, main, "cmd-]", "alt-right"),
        row!(
            "Unreads filter",
            UnreadsFilter,
            main,
            "cmd-shift-u",
            "ctrl-shift-u"
        ),
        row!(
            "Channel info",
            ChannelInfo,
            main,
            "cmd-shift-i",
            "ctrl-shift-i"
        ),
        row!(
            "Toggle right pane",
            ToggleRightPane,
            main,
            "cmd-.",
            "ctrl-."
        ),
        row!(
            "Expand right pane",
            ExpandRightPane,
            main,
            "cmd-shift-.",
            "ctrl-shift-."
        ),
        row!(
            "Recent mentions",
            RecentMentions,
            main,
            "cmd-shift-m",
            "ctrl-shift-m"
        ),
        row!(
            "All unreads",
            AllUnreads,
            main,
            "cmd-shift-a",
            "ctrl-shift-a"
        ),
        row!(
            "Saved messages",
            SavedMessages,
            main,
            "cmd-shift-b",
            "ctrl-shift-b"
        ),
        row!("Note to self", NoteToSelf, main, "cmd-alt-n", "ctrl-alt-n"),
        row!("Upload files", UploadFiles, main, "cmd-u", "ctrl-u"),
        row!("Bold", FormatBold, Some(COMPOSER), "cmd-b", "ctrl-b"),
        row!(
            "Preview message",
            TogglePreview,
            Some(COMPOSER),
            "cmd-alt-p",
            "ctrl-alt-p"
        ),
        row!("Italic", FormatItalic, Some(COMPOSER), "cmd-i", "ctrl-i"),
        row!(
            "Paste as plain text",
            PastePlainText,
            Some(COMPOSER),
            "cmd-shift-v",
            "ctrl-shift-v"
        ),
        row!(
            "Paste as quote",
            PasteAsQuote,
            Some(COMPOSER),
            "cmd-alt-shift-v",
            "ctrl-alt-shift-v"
        ),
        row!(
            "Link",
            InsertLink,
            Some(COMPOSER),
            "cmd-alt-k",
            "ctrl-alt-k"
        ),
        row!(
            "Strikethrough",
            FormatStrike,
            Some(COMPOSER),
            "cmd-shift-x",
            "ctrl-shift-x"
        ),
        row!(
            "Inline code",
            FormatCode,
            Some(COMPOSER),
            "cmd-shift-c",
            "ctrl-shift-c"
        ),
        row!(
            "Code block",
            FormatCodeBlock,
            Some(COMPOSER),
            "cmd-alt-shift-c",
            "ctrl-alt-shift-c"
        ),
        row!(
            "Quote",
            FormatQuote,
            Some(COMPOSER),
            "shift-alt-9",
            "shift-alt-9"
        ),
        row!(
            "Bulleted list",
            FormatBullets,
            Some(COMPOSER),
            "shift-alt-8",
            "shift-alt-8"
        ),
        row!(
            "Numbered list",
            FormatNumbers,
            Some(COMPOSER),
            "shift-alt-7",
            "shift-alt-7"
        ),
        row!(
            "Emoji picker",
            ToggleEmojiPicker,
            Some(COMPOSER),
            "cmd-shift-e",
            "ctrl-shift-e"
        ),
        row!(
            "Formatting bar",
            ToggleFormatting,
            Some(COMPOSER_OR_EDIT),
            "cmd-alt-t",
            "ctrl-alt-t"
        ),
        row!(
            "Edit last message",
            EditLastMessage,
            Some(COMPOSER_EMPTY),
            "up",
            "up"
        ),
        row!(
            "Undo edit",
            UndoEdit,
            Some(COMPOSER_EMPTY),
            "cmd-z",
            "ctrl-z"
        ),
        row!(
            "Reply to last message",
            ReplyToLastMessage,
            Some(COMPOSER_EMPTY),
            "shift-up",
            "shift-up"
        ),
        row!(
            "Previous sent message",
            PreviousSentMessage,
            Some(COMPOSER),
            "cmd-up",
            "ctrl-up"
        ),
        row!(
            "Next sent message",
            NextSentMessage,
            Some(COMPOSER),
            "cmd-down",
            "ctrl-down"
        ),
        row!(
            "React to last message",
            ReactToLastMessage,
            main,
            "cmd-shift-\\",
            "ctrl-shift-\\"
        ),
        row!(
            "Open result in new window",
            OpenResultInNewWindow,
            Some(SWITCHER),
            "cmd-enter",
            "ctrl-enter"
        ),
        row!(
            "Open result in split view",
            OpenResultInSplit,
            Some(SWITCHER),
            "alt-enter",
            "alt-enter"
        ),
        row!(
            "Go to my last message",
            GoToMyLastMessage,
            main,
            "cmd-shift-g",
            "ctrl-shift-g"
        ),
        row!(
            "Jump to new messages",
            JumpToNewMessages,
            main,
            "cmd-alt-u",
            "ctrl-alt-u"
        ),
        row!(
            "Focus composer",
            FocusComposer,
            main,
            "cmd-shift-l",
            "ctrl-shift-l"
        ),
        row!(
            "Mark channel read",
            MarkChannelRead,
            Some(CHANNEL_VIEW),
            "escape",
            "escape"
        ),
        row!(
            "Mark all read",
            MarkAllRead,
            Some(CHANNEL_VIEW),
            "shift-escape",
            "shift-escape"
        ),
        row!(
            "Toggle sidebar",
            ToggleSidebar,
            main,
            "cmd-shift-d",
            "ctrl-shift-d"
        ),
        row!(
            "Focus mode",
            ToggleFocusMode,
            main,
            "cmd-shift-h",
            "ctrl-shift-h"
        ),
        row!(
            "Reopen closed thread",
            ReopenThread,
            main,
            "cmd-shift-t",
            "ctrl-shift-t"
        ),
        row!(
            "Close right pane",
            CloseRightPane,
            Some(RIGHT_PANE),
            "escape",
            "escape"
        ),
        row!(
            "Cancel adding server",
            CancelAddServer,
            Some(ADD_SERVER),
            "escape",
            "escape"
        ),
        row!("Zoom in", ZoomIn, main, "cmd-=", "ctrl-="),
        row!("Zoom out", ZoomOut, main, "cmd--", "ctrl--"),
        row!("Reset zoom", ResetZoom, main, "cmd-0", "ctrl-0"),
        row!(
            "Toggle full screen",
            ToggleFullScreen,
            // Any window: a pop-out fills the screen as the main one does.
            None,
            "ctrl-cmd-f",
            "f11"
        ),
        row!(
            "Toggle dark mode",
            ToggleDarkMode,
            None,
            "cmd-shift-y",
            "ctrl-shift-y"
        ),
        row!("Settings", OpenSettings, None, "cmd-,", "ctrl-,"),
        row!("Keyboard shortcuts", ShowShortcuts, main, "cmd-/", "ctrl-/"),
        row!(
            "Open in new window",
            OpenInNewWindow,
            main,
            "cmd-shift-o",
            "ctrl-shift-o"
        ),
        row!(
            "Close window",
            CloseWindow,
            // A pop-out closes itself; the main window does what its red
            // button does: on macOS it hides Matty, which keeps syncing
            // (#929), and the dock brings it back (#615).
            None,
            "cmd-w",
            "ctrl-w"
        ),
        row!(
            "Open in split view",
            OpenInSplitView,
            main,
            "cmd-\\",
            "ctrl-\\"
        ),
        row!("Focus other pane", FocusOtherPane, main, "f6", "f6"),
        row!("Swap panes", SwapPanes, main, "cmd-alt-\\", "ctrl-alt-\\"),
        row!("Close pane", ClosePane, main, "cmd-alt-w", "ctrl-alt-w"),
        // Off until turned on in Settings > Keyboard.
        row!("Go to Threads", GoToThreads, Some(GO_TO), "g t", "g t"),
        row!("Go to Drafts", GoToDrafts, Some(GO_TO), "g d", "g d"),
        row!("Go to mentions", GoToMentions, Some(GO_TO), "g m", "g m"),
        row!("Go to saved messages", GoToSaved, Some(GO_TO), "g s", "g s"),
        row!("Go to unreads", GoToUnreads, Some(GO_TO), "g u", "g u"),
    ];
    // Quits even while "Keep running when closed" keeps Matty running
    // after its window closes; Ctrl+Q as in the Mattermost desktop app.
    // A browser tab has nothing to quit.
    if crate::calls::AVAILABLE {
        rows.extend([
            // In every window, as a call outlives what is on screen.
            row!(
                "Mute in a call",
                ToggleCallMute,
                None,
                "cmd-shift-space",
                "ctrl-shift-space"
            ),
            row!(
                "Start or join a call",
                StartOrJoinCall,
                main,
                "cmd-alt-s",
                "ctrl-alt-s"
            ),
        ]);
    }
    if !cfg!(target_family = "wasm") {
        use crate::menu::Quit;
        rows.push(row!("Quit Matty", Quit, None, "cmd-q", "ctrl-q"));
    }
    rows
}

/// Cmd+Option+1…9 on macOS and Ctrl+Alt+1…9 elsewhere switch to the team
/// in that place on the rail, as in Mattermost (#89). Like
/// [`server_bindings`] they stay out of [`bindings`].
fn team_bindings() -> [Binding; 9] {
    let main = Some(MAIN_WINDOW);
    [
        row!("Team 1", SwitchTeam1, main, "cmd-alt-1", "ctrl-alt-1"),
        row!("Team 2", SwitchTeam2, main, "cmd-alt-2", "ctrl-alt-2"),
        row!("Team 3", SwitchTeam3, main, "cmd-alt-3", "ctrl-alt-3"),
        row!("Team 4", SwitchTeam4, main, "cmd-alt-4", "ctrl-alt-4"),
        row!("Team 5", SwitchTeam5, main, "cmd-alt-5", "ctrl-alt-5"),
        row!("Team 6", SwitchTeam6, main, "cmd-alt-6", "ctrl-alt-6"),
        row!("Team 7", SwitchTeam7, main, "cmd-alt-7", "ctrl-alt-7"),
        row!("Team 8", SwitchTeam8, main, "cmd-alt-8", "ctrl-alt-8"),
        row!("Team 9", SwitchTeam9, main, "cmd-alt-9", "ctrl-alt-9"),
    ]
}

/// Cmd/Ctrl+1…9 switch to the saved server in that place on the rail
/// (PLAN §4.4, #206). They stay out of [`bindings`], whose rows the
/// shortcut sheet and the menu bar list one by one.
fn server_bindings() -> [Binding; 9] {
    let main = Some(MAIN_WINDOW);
    [
        row!("Server 1", SwitchServer1, main, "cmd-1", "ctrl-1"),
        row!("Server 2", SwitchServer2, main, "cmd-2", "ctrl-2"),
        row!("Server 3", SwitchServer3, main, "cmd-3", "ctrl-3"),
        row!("Server 4", SwitchServer4, main, "cmd-4", "ctrl-4"),
        row!("Server 5", SwitchServer5, main, "cmd-5", "ctrl-5"),
        row!("Server 6", SwitchServer6, main, "cmd-6", "ctrl-6"),
        row!("Server 7", SwitchServer7, main, "cmd-7", "ctrl-7"),
        row!("Server 8", SwitchServer8, main, "cmd-8", "ctrl-8"),
        row!("Server 9", SwitchServer9, main, "cmd-9", "ctrl-9"),
    ]
}

/// The keys that move through an open PDF. Like a list's or a text field's
/// they belong to the control, so they stay out of [`bindings`]; finding,
/// zooming and going back are the window's own shortcuts, which the viewer
/// answers. Bound after those, so that they win while the pages have the
/// focus.
#[cfg(pdf)]
fn pdf_bindings() -> Vec<KeyBinding> {
    use blood_pdf_gpui::actions::*;
    /// The pages, not the boxes over them, which take letters.
    const PAGES: Option<&str> = Some("PdfPages");
    let command = |mac, other| match Platform::current() {
        Platform::MacOs => mac,
        Platform::Other => other,
    };
    vec![
        KeyBinding::new("up", LineUp, PAGES),
        KeyBinding::new("down", LineDown, PAGES),
        KeyBinding::new("left", LineLeft, PAGES),
        KeyBinding::new("right", LineRight, PAGES),
        KeyBinding::new("pageup", ScreenUp, PAGES),
        KeyBinding::new("pagedown", ScreenDown, PAGES),
        KeyBinding::new("shift-space", ScreenUp, PAGES),
        // Ticks the box the keyboard is in, or scrolls.
        KeyBinding::new("space", Toggle, PAGES),
        KeyBinding::new("home", FirstPage, PAGES),
        KeyBinding::new("end", LastPage, PAGES),
        // From link to link, and into one.
        KeyBinding::new("tab", NextField, PAGES),
        KeyBinding::new("shift-tab", PreviousField, PAGES),
        KeyBinding::new("enter", LeaveField, PAGES),
        KeyBinding::new(command("cmd-c", "ctrl-c"), Copy, PAGES),
        KeyBinding::new(command("cmd-a", "ctrl-a"), SelectAll, PAGES),
        KeyBinding::new(command("cmd-g", "ctrl-g"), FindNext, PAGES),
        KeyBinding::new(command("cmd-shift-g", "ctrl-shift-g"), FindPrevious, PAGES),
        KeyBinding::new(command("cmd-p", "ctrl-p"), Print, Some("PdfView")),
        // Drops the selection; without one it goes on and closes the viewer.
        KeyBinding::new("escape", Dismiss, PAGES),
    ]
}

/// A window row's context as a predicate that matches at the depth of the
/// focused element, not of the window: `MainWindow && !Input` becomes
/// `!Input && (MainWindow > !Nowhere)`. The `!Input` stays outside the
/// `>`, where it still sees the whole stack; under it, it would see only
/// the part above the text field and match there. `None` for a row that
/// belongs to one view.
pub fn anywhere(context: &'static str) -> Option<&'static str> {
    if context == MAIN_WINDOW {
        return Some(MAIN_WINDOW_ANYWHERE);
    }
    let rest = context.strip_prefix("MainWindow && ")?;
    Some(interned(format!("{rest} && ({MAIN_WINDOW_ANYWHERE})")))
}

/// Every way a platform reports the keys a row names. A row says
/// `cmd-shift-.`, but Shift with a symbol key never arrives like that:
/// macOS and Linux report the shifted character without Shift (`cmd->`),
/// and a browser reports it with Shift (`cmd-shift->`). Bound only as
/// written, such a row works in tests, which replay the written form, and
/// nowhere else. Letters and named keys arrive as written.
pub fn spellings(keys: &'static str) -> Vec<&'static str> {
    const MODIFIERS: [&str; 5] = ["ctrl-", "alt-", "shift-", "cmd-", "fn-"];
    const SHIFTED: [(&str, &str); 21] = [
        (".", ">"),
        (",", "<"),
        ("/", "?"),
        ("\\", "|"),
        ("=", "+"),
        ("-", "_"),
        ("[", "{"),
        ("]", "}"),
        (";", ":"),
        ("'", "\""),
        ("`", "~"),
        ("1", "!"),
        ("2", "@"),
        ("3", "#"),
        ("4", "$"),
        ("5", "%"),
        ("6", "^"),
        ("7", "&"),
        ("8", "*"),
        ("9", "("),
        ("0", ")"),
    ];
    let mut written = vec![keys];
    let mut key = keys;
    let mut modifiers = Vec::new();
    while let Some(modifier) = MODIFIERS
        .iter()
        .find(|modifier| key.starts_with(**modifier) && key.len() > modifier.len())
    {
        modifiers.push(*modifier);
        key = &key[modifier.len()..];
    }
    let shifted = SHIFTED
        .iter()
        .find(|(plain, _)| *plain == key)
        .map(|(_, shifted)| *shifted);
    if let Some(shifted) = shifted
        && modifiers.contains(&"shift-")
    {
        let without: String = modifiers
            .iter()
            .filter(|modifier| **modifier != "shift-")
            .copied()
            .collect();
        written.push(interned(format!("{without}{shifted}")));
        written.push(interned(format!("{}{shifted}", modifiers.concat())));
    }
    written
}

/// `keys` for as long as the app runs, which is how long GPUI keeps a
/// binding's keys. The handful of spellings are kept once each.
fn interned(keys: String) -> &'static str {
    static KEPT: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(found) = kept.iter().find(|found| **found == keys) {
        return found;
    }
    let keys: &'static str = keys.leak();
    kept.push(keys);
    keys
}

/// Whether `keys` pressed after G go somewhere ([`GO_TO`]).
pub fn ends_go_to(keys: &Keystroke) -> bool {
    !keys.modifiers.modified()
        && bindings()
            .iter()
            .filter_map(|row| row.keys(Platform::current()).strip_prefix("g "))
            .any(|letter| letter == keys.key)
}

/// Installs the bindings for the platform Matty runs on.
pub fn bind(cx: &mut App) {
    let platform = Platform::current();
    let main = Some(MAIN_WINDOW);
    let mut rows = bindings();
    rows.extend([
        // Cmd/Ctrl with the + key zooms in whether or not Shift is held, as
        // in every browser and editor.
        row!("Zoom in", ZoomIn, main, "cmd-shift-=", "ctrl-shift-="),
        // Cmd/Ctrl+B is Bold while typing, as in Mattermost and Slack.
        // Anywhere else in the window it shows or hides the sidebar, as in
        // most editors.
        row!(
            "Toggle sidebar",
            ToggleSidebar,
            Some(NOT_TYPING),
            "cmd-b",
            "ctrl-b"
        ),
        // Mattermost's keys where Matty's row names another: Channel info
        // and the emoji picker take Alt there instead of Shift.
        row!("Channel info", ChannelInfo, main, "cmd-alt-i", "ctrl-alt-i"),
        row!(
            "Emoji picker",
            ToggleEmojiPicker,
            Some(COMPOSER),
            "cmd-alt-e",
            "ctrl-alt-e"
        ),
    ]);
    rows.extend(server_bindings());
    rows.extend(team_bindings());
    let mut keymap = Vec::new();
    // GPUI holds a G that may start a go-to key back, and lets it go after a
    // second only where G is bound by itself too. Nothing handles this
    // action, so the G then goes on to be typed.
    keymap.push(KeyBinding::new("g", GoTo, Some(GO_TO)));
    for row in &rows {
        for keys in spellings(row.keys(platform)) {
            keymap.push((row.bind)(keys, row.context));
        }
    }
    cx.bind_keys(keymap);

    // GPUI gives a key to the binding whose context matches deepest, and
    // counts a binding with no context as deep as the focused element. A
    // shortcut bound on `MainWindow` matches at the window's own depth, so
    // with focus anywhere inside it lost the key to whatever else bound it:
    // a text field's editing keys, which differ by OS and in the browser
    // (Cmd+[ and Cmd+] indent on macOS, Alt+Left and Alt+Right move by word
    // on the web, Alt+Shift+Up and Down add a cursor on Linux), or a
    // toolkit-wide key such as the inspector's Ctrl+Shift+I, which took
    // Channel info away from the sidebar. Every window shortcut is bound a
    // second time where it matches at the focused element's depth, after
    // the toolkit's keys, and the later binding wins a tie: a window
    // shortcut works the same wherever focus is, whatever binds its key
    // now or later.
    let mut keymap = Vec::new();
    for row in &rows {
        let Some(context) = row.context.and_then(anywhere) else {
            continue;
        };
        for keys in spellings(row.keys(platform)) {
            keymap.push((row.bind)(keys, Some(context)));
        }
    }
    cx.bind_keys(keymap);
    #[cfg(pdf)]
    cx.bind_keys(blood_pdf_gpui::text_keys());
    #[cfg(pdf)]
    cx.bind_keys(pdf_bindings());

    // Cmd/Ctrl+F finds a setting.
    let find = if platform == Platform::MacOs {
        "cmd-f"
    } else {
        "ctrl-f"
    };
    cx.bind_keys([KeyBinding::new(find, FocusSearch, Some(SETTINGS))]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn browsers_keep_tab_and_window_keys() {
        for keys in [
            "cmd-w",
            "ctrl-w",
            "cmd-shift-n",
            "ctrl-t",
            "cmd-1",
            "ctrl-9",
            "ctrl-tab",
            "ctrl-shift-tab",
        ] {
            assert!(super::kept_by_browsers(keys), "{keys}");
        }
        for keys in [
            "cmd-k",
            "cmd-alt-1",
            "ctrl-0",
            "cmd-10",
            "alt-w",
            "cmd-shift-k",
        ] {
            assert!(!super::kept_by_browsers(keys), "{keys}");
        }
        // The desktop app keeps every shortcut.
        assert!(!super::browser_keeps("cmd-w"));
    }

    #[test]
    fn browsers_on_apple_platforms_use_the_mac_keymap() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
        assert_eq!(Platform::from_user_agent(mac, "MacIntel"), Platform::MacOs);
        let ipad = "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15";
        assert_eq!(Platform::from_user_agent(ipad, "iPad"), Platform::MacOs);
        let windows =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/130.0.0.0";
        assert_eq!(Platform::from_user_agent(windows, "Win32"), Platform::Other);
        let linux = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/130.0.0.0";
        assert_eq!(
            Platform::from_user_agent(linux, "Linux x86_64"),
            Platform::Other
        );
        let android =
            "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/130.0.0.0 Mobile";
        assert_eq!(
            Platform::from_user_agent(android, "Linux armv8l"),
            Platform::Other
        );
    }

    use std::collections::HashMap;

    use super::*;

    #[test]
    fn no_two_bindings_collide_per_platform() {
        for platform in [Platform::MacOs, Platform::Other] {
            let mut seen: HashMap<(&str, Option<&str>), &str> = HashMap::new();
            for row in bindings() {
                if let Some(other) = seen.insert((row.keys(platform), row.context), row.label) {
                    panic!(
                        "{platform:?}: `{}` in {:?} is bound to both {other} and {}",
                        row.keys(platform),
                        row.context,
                        row.label
                    );
                }
            }
        }
    }

    #[test]
    fn server_and_team_switches_take_their_place_and_no_other_shortcut() {
        for platform in [Platform::MacOs, Platform::Other] {
            let taken: Vec<_> = bindings()
                .into_iter()
                .map(|row| row.keys(platform))
                .collect();
            let modifier = match platform {
                Platform::MacOs => "cmd",
                Platform::Other => "ctrl",
            };
            for (n, (server, team)) in (1..).zip(server_bindings().iter().zip(&team_bindings())) {
                assert_eq!(server.keys(platform), format!("{modifier}-{n}"));
                assert_eq!(team.keys(platform), format!("{modifier}-alt-{n}"));
                assert_eq!((server.action)().name(), format!("matty::SwitchServer{n}"));
                assert_eq!((team.action)().name(), format!("matty::SwitchTeam{n}"));
                for row in [server, team] {
                    let keys = row.keys(platform);
                    assert!(!taken.contains(&keys), "{keys} is taken");
                }
            }
        }
    }

    #[test]
    fn a_shifted_symbol_is_bound_as_every_platform_reports_it() {
        assert_eq!(
            spellings("cmd-shift-."),
            ["cmd-shift-.", "cmd->", "cmd-shift->"]
        );
        assert_eq!(
            spellings("ctrl-shift-\\"),
            ["ctrl-shift-\\", "ctrl-|", "ctrl-shift-|"]
        );
        assert_eq!(
            spellings("ctrl-shift-="),
            ["ctrl-shift-=", "ctrl-+", "ctrl-shift-+"]
        );
        // Letters, named keys and unshifted symbols arrive as written.
        assert_eq!(spellings("cmd-shift-k"), ["cmd-shift-k"]);
        assert_eq!(spellings("alt-shift-up"), ["alt-shift-up"]);
        assert_eq!(spellings("cmd-["), ["cmd-["]);
        assert_eq!(spellings("ctrl--"), ["ctrl--"]);
        for keys in super::bindings()
            .iter()
            .flat_map(|row| [row.macos, row.other])
            .flat_map(spellings)
        {
            for keystroke in keys.split(' ') {
                assert!(
                    gpui_kit::Keystroke::parse(keystroke).is_ok(),
                    "{keys} does not parse"
                );
            }
        }
    }

    /// A window row is bound again at the focused element's depth, where it
    /// outranks a text field's keys. That is only right for a key no text
    /// field needs: one with Cmd, Ctrl or Alt, or a function key.
    #[test]
    fn a_window_row_matches_at_any_depth_and_never_takes_a_typing_key() {
        use gpui_kit::{KeyBindingContextPredicate, KeyContext};
        let stack = |names: &[&str]| -> Vec<KeyContext> {
            names
                .iter()
                .map(|name| KeyContext::parse(name).unwrap())
                .collect()
        };
        let depth = |context: &str, names: &[&str]| {
            KeyBindingContextPredicate::parse(context)
                .unwrap()
                .depth_of(&stack(names))
        };
        let composer = ["MainWindow", "ChannelView", "Composer", "Input"];
        let sidebar = ["MainWindow", "SelectionRoot", "SidebarSortable"];
        // As written a window row matches at the window; rebound, at the
        // focused element.
        assert_eq!(depth(MAIN_WINDOW, &composer), Some(1));
        assert_eq!(depth(anywhere(MAIN_WINDOW).unwrap(), &composer), Some(4));
        assert_eq!(depth(anywhere(MAIN_WINDOW).unwrap(), &sidebar), Some(3));
        // What a row leaves out stays out.
        let not_typing = anywhere(super::NOT_TYPING).unwrap();
        assert_eq!(depth(not_typing, &composer), None);
        assert_eq!(depth(not_typing, &sidebar), Some(3));
        // Another window's fields are not this window's.
        assert_eq!(
            depth(anywhere(MAIN_WINDOW).unwrap(), &["Settings", "Input"]),
            None
        );
        assert_eq!(anywhere(super::COMPOSER), None);

        for row in bindings() {
            if row.context.and_then(anywhere).is_none() {
                continue;
            }
            // The go-to keys are letters, and stay out of every place that
            // takes letters.
            if row.group() == KeyGroup::GoTo {
                let context = row.context.unwrap();
                for context in [context, anywhere(context).unwrap()] {
                    assert_eq!(
                        depth(context, &sidebar),
                        Some(if context == GO_TO { 1 } else { 3 })
                    );
                    for taken in [
                        composer.as_slice(),
                        &["MainWindow GoToOff", "SelectionRoot"],
                        &["MainWindow", "GpuicnDismiss"],
                        &["MainWindow", "Dialog"],
                        &["MainWindow", "Select"],
                        &["PopOut"],
                    ] {
                        assert_eq!(depth(context, taken), None, "{}: {taken:?}", row.label);
                    }
                }
                continue;
            }
            for keys in [row.macos, row.other] {
                let keystroke = gpui_kit::Keystroke::parse(keys).unwrap();
                let modifiers = keystroke.modifiers;
                let function_key = keystroke.key.len() > 1
                    && keystroke.key.starts_with('f')
                    && keystroke.key[1..].chars().all(|c| c.is_ascii_digit());
                assert!(
                    modifiers.control || modifiers.platform || modifiers.alt || function_key,
                    "{} ({keys}) would take a key from text fields",
                    row.label
                );
            }
        }
    }

    #[test]
    fn every_action_has_one_row() {
        let mut names: Vec<&str> = bindings().iter().map(|row| (row.action)().name()).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "an action appears in two rows");
        let calls = if crate::calls::AVAILABLE { 2 } else { 0 };
        let quit = usize::from(!cfg!(target_family = "wasm"));
        assert_eq!(count, 77 + calls + quit);
    }

    #[test]
    fn every_row_and_message_key_has_a_name() {
        for row in bindings() {
            assert_eq!(row.name(), row.label, "keymap.ftl lacks {:?}", row.label);
        }
        for (_, label) in MESSAGE_KEYS {
            assert_eq!(message_key_name(label), label, "keymap.ftl lacks {label:?}");
        }
    }

    #[test]
    fn composer_shortcuts_are_listed_with_the_message_ones() {
        for row in bindings() {
            if row.context == Some(COMPOSER) {
                assert_eq!(row.group(), KeyGroup::Messages, "{}", row.label);
            }
            if row.label == "Note to self" {
                assert_eq!(row.group(), KeyGroup::Navigation);
            }
        }
    }
}
