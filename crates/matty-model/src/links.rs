//! Where a link in a message goes: `~channel`, `@user` and `#hashtag`
//! (rewritten to `matty://` links by `matty-markdown`), this server's
//! permalinks and channel URLs, and everything else in the browser. The
//! desktop and the phone app both ask [`route`].

use crate::deeplink::{DeepLink, page_url};
use matty_api::models::Channel;

/// Where a clicked link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A channel by URL name: in `team` (a team name) from a channel URL,
    /// or in the team on screen from `~name`.
    Channel {
        /// The team's name, unless it is the one on screen.
        team: Option<String>,
        /// The channel's URL name.
        name: String,
    },
    /// A person by username.
    User(String),
    /// A hashtag, without the `#`: a message search for it.
    Hashtag(String),
    /// A post on this server: its channel, at the post. Also the server's
    /// redirect to it, `/_redirect/pl/{post_id}`, as notification emails
    /// write it.
    Permalink {
        /// The post.
        post_id: String,
    },
    /// A group message by its people's usernames, as its URL names them
    /// (`{team}/messages/ana__ben`): the conversation, created if need be.
    GroupMessage {
        /// The team.
        team: String,
        /// The people's usernames, in the URL's order.
        users: Vec<String>,
    },
    /// The server's own page (`{server}`, with or without its slash):
    /// the team on screen, at home.
    ServerHome,
    /// A team's home page (`{team}`): the team, at its default channel.
    Home {
        /// The team.
        team: String,
    },
    /// A team's threads page (`{team}/threads`).
    Threads {
        /// The team.
        team: String,
    },
    /// Add these people to the channel: the server's "did not get
    /// notified" message offers it (#1018).
    AddToChannel {
        /// The channel.
        channel_id: String,
        /// The people.
        user_ids: Vec<String>,
    },
    /// Nothing to open: `@here`, an emoji, or a `matty://` link Matty
    /// does not know.
    Nothing,
    /// Anywhere else: the system browser.
    External(String),
}

/// Where `url` goes. `server` is the signed-in server's address, and
/// `teams` the names of the user's teams: a channel URL in another team
/// opens in the browser, since Matty cannot show it.
pub fn route(url: &str, server: Option<&str>, teams: &[&str]) -> LinkTarget {
    if let Some(entity) = url.strip_prefix("matty://") {
        return entity_target(entity);
    }
    server
        .and_then(|server| server_target(url, server, Some(teams)))
        .unwrap_or_else(|| LinkTarget::External(url.to_owned()))
}

/// Whether the system opens `url` without asking: a web page, or an address
/// to write to or call. Anything else may start a program.
pub fn opens_directly(url: &str) -> bool {
    url::Url::parse(url)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https" | "mailto" | "tel"))
}

/// `matty://user/ana` and the rest of `matty-markdown`'s entity links.
fn entity_target(entity: &str) -> LinkTarget {
    let (kind, value) = entity.split_once('/').unwrap_or((entity, ""));
    if value.is_empty() {
        return LinkTarget::Nothing;
    }
    match kind {
        "user" => LinkTarget::User(value.to_owned()),
        "channel" => LinkTarget::Channel {
            team: None,
            name: value.to_owned(),
        },
        "hashtag" => LinkTarget::Hashtag(value.to_owned()),
        "add-to-channel" => match value.split_once('/') {
            Some((channel_id, ids)) if !channel_id.is_empty() && !ids.is_empty() => {
                LinkTarget::AddToChannel {
                    channel_id: channel_id.to_owned(),
                    user_ids: ids.split(',').map(str::to_owned).collect(),
                }
            }
            _ => LinkTarget::Nothing,
        },
        _ => LinkTarget::Nothing,
    }
}

/// Whether `url` is a post, channel or direct message page of `server`
/// or the server's own page, whichever team it names: a link Matty can
/// open once it shows that server (#206), whose teams it does not know
/// until then.
pub fn opens_on(url: &str, server: &str) -> bool {
    server_target(url, server, None).is_some()
}

/// A link into this server's web app: `{server}/{team}/pl/{post_id}`,
/// `{server}/{team}/channels/{name}` or `{server}/{team}/messages/@{user}`,
/// and the rest of its pages: the server's redirect to a post, a team's
/// home and threads pages, a group message by its people, and the server's
/// own page. With `teams`, they open only through one of them; with `None`,
/// through any, save a team's home and threads pages, which look like any
/// other page. The `mattermost://` form of one opens as the page does.
fn server_target(url: &str, server: &str, teams: Option<&[&str]>) -> Option<LinkTarget> {
    let web = match DeepLink::parse(url) {
        Some(DeepLink::Page { host, path }) => page_url(&host, &path, server)?,
        _ => url.to_owned(),
    };
    let url = url::Url::parse(&web).ok()?;
    let server = url::Url::parse(server).ok()?;
    if url.origin() != server.origin() {
        return None;
    }
    let base: Vec<&str> = server.path_segments()?.filter(|s| !s.is_empty()).collect();
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let rest = segments.strip_prefix(base.as_slice())?;
    let id_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let id_like = |value: &str| !value.is_empty() && value.chars().all(id_char);
    // The server's own redirect, as notification emails write it: the post
    // alone, whichever team it is in.
    if let ["_redirect", "pl", post_id] = rest
        && id_like(post_id)
    {
        return Some(LinkTarget::Permalink {
            post_id: (*post_id).to_owned(),
        });
    }
    // The server's own page opens the team on screen, whichever team
    // that is, so it needs no team names.
    let [team, rest @ ..] = rest else {
        return Some(LinkTarget::ServerHome);
    };
    let named = |teams: Option<&[&str]>| {
        teams.is_some_and(|teams| teams.iter().any(|known| known.eq_ignore_ascii_case(team)))
    };
    // A post id names one post on the server, whichever team the link went
    // through.
    if let ["pl", post_id] = rest
        && id_like(post_id)
    {
        return Some(LinkTarget::Permalink {
            post_id: (*post_id).to_owned(),
        });
    }
    // Every other page opens only through a team the user is in, once the
    // teams are known. Without them (a link to another saved server, an
    // address pasted at sign-in) only the shapes a post, channel or
    // message page has count: a team's home page looks like any other page.
    let known =
        teams.is_none_or(|teams| teams.iter().any(|known| known.eq_ignore_ascii_case(team)));
    match rest {
        // A team's home page.
        [] if named(teams) => Some(LinkTarget::Home {
            team: (*team).to_owned(),
        }),
        // Its threads page.
        ["threads"] if named(teams) => Some(LinkTarget::Threads {
            team: (*team).to_owned(),
        }),
        [kind, value] if known => {
            // Usernames, unlike channel names and post IDs, can contain dots.
            let username =
                |name: &str| !name.is_empty() && name.chars().all(|c| id_char(c) || c == '.');
            // A group message by its name, `ana__ben`, under either word the
            // web app writes after it; a channel's name never has `__`.
            let group = |value: &str| {
                let users: Vec<String> = value.split("__").map(str::to_owned).collect();
                (users.len() >= 2 && users.iter().all(|user| username(user))).then(|| {
                    LinkTarget::GroupMessage {
                        team: (*team).to_owned(),
                        users,
                    }
                })
            };
            match *kind {
                "channels" => group(value).or_else(|| {
                    id_like(value).then(|| LinkTarget::Channel {
                        team: Some((*team).to_owned()),
                        name: (*value).to_owned(),
                    })
                }),
                "messages" => match value.strip_prefix('@') {
                    Some(user) => username(user).then(|| LinkTarget::User(user.to_owned())),
                    // The name the server gives a group message, a hash of
                    // its people: what the web app's own address holds.
                    None if value.len() == 40 && value.chars().all(|c| c.is_ascii_hexdigit()) => {
                        Some(LinkTarget::Channel {
                            team: Some((*team).to_owned()),
                            name: (*value).to_owned(),
                        })
                    }
                    None => group(value),
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// What to do with the channel a link named, once found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// The user is in it: open it.
    Open,
    /// A public channel the user is not in: offer to join.
    Join,
    /// A channel of a team the user is not on.
    OtherTeam,
    /// Private, archived, or otherwise not the user's to open.
    Closed,
}

/// Whether the user can open `channel` from a link: `member` says it is
/// in one of the user's teams' sidebars, `on_team` that the user is on its
/// team. A channel of another of the user's teams opens there, its team
/// shown first (#89).
pub fn opening(channel: &Channel, member: bool, on_team: bool) -> Opening {
    if member {
        return Opening::Open;
    }
    if !on_team {
        return Opening::OtherTeam;
    }
    if channel.kind == "O" && channel.delete_at == 0 {
        Opening::Join
    } else {
        Opening::Closed
    }
}

/// The site a link's text names and the one it goes to, when they differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// The site the text names.
    pub shown: String,
    /// The site it goes to.
    pub real: String,
}

/// Whether a link to `url` whose text is `label` shows another site there.
pub fn mismatch(label: &str, url: &str) -> Option<Mismatch> {
    let real = web_host(url)?;
    let shown = label_host(label)?;
    (!same_site(&shown, &real) && !names_a_file(label, &shown, url, &real))
        .then_some(Mismatch { shown, real })
}

/// Endings of files and products, such as `package.json` and `Node.js`,
/// that no site has.
const FILE_ENDINGS: &[&str] = &[
    "bat", "cfg", "conf", "cpp", "csproj", "css", "csv", "dart", "deb", "diff", "dll", "dmg",
    "doc", "docx", "env", "exe", "ftl", "gif", "gradle", "gz", "hpp", "htm", "html", "ini",
    "ipynb", "jar", "jpeg", "jpg", "js", "json", "jsx", "key", "kt", "lock", "log", "mdx", "mjs",
    "msi", "odt", "patch", "pdf", "php", "plist", "png", "ppt", "pptx", "rb", "rpm", "rst", "scss",
    "sln", "sql", "sqlite", "svg", "tar", "toml", "ts", "tsx", "txt", "vue", "webp", "xls", "xlsx",
    "xml", "yaml", "yml",
];

/// Endings that files and sites share: `main.rs` and `acme.rs`.
const SHARED_ENDINGS: &[&str] = &[
    "cc", "java", "md", "mm", "mov", "pl", "ps", "py", "rs", "sh", "swift", "zip",
];

/// Where source files are linked to by name.
const CODE_HOSTS: &[&str] = &["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];

/// Whether a link's text, which reads as the site `shown`, is a file's name
/// instead: `package.json`, but not `acme.com.json`. With an ending sites
/// have too, only a link to a file of that name on a code host `real` is one.
/// `release_notes.md` always is, and so is a method such as `client.connect()`.
fn names_a_file(label: &str, shown: &str, url: &str, real: &str) -> bool {
    // Nobody can own a domain with a `_` or `*` in its name. A site under a
    // domain can have one: `my_team.github.io`.
    let owned = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let domain = shown.rsplit('.').nth(1);
    if domain.is_some_and(|name| !name.chars().all(owned)) {
        return true;
    }
    let method = label.split_once("()").map(|(name, _)| name);
    if method.is_some_and(|name| {
        name.trim_start_matches(|c: char| !c.is_alphanumeric())
            .eq_ignore_ascii_case(shown)
    }) {
        return true;
    }
    let Some((name, ending)) = shown.split_once('.') else {
        return false;
    };
    if name.is_empty() || ending.contains('.') {
        return false;
    }
    if FILE_ENDINGS.contains(&ending) {
        return true;
    }
    let bare = label.split(':').next().unwrap_or(label).trim();
    SHARED_ENDINGS.contains(&ending)
        && CODE_HOSTS.contains(&real)
        && bare.eq_ignore_ascii_case(shown)
        && url::Url::parse(url).is_ok_and(|url| {
            url.path_segments()
                .and_then(|mut path| path.next_back())
                .is_some_and(|file| file.eq_ignore_ascii_case(shown))
        })
}

/// The host of an `http(s)` address, without `www.`.
pub fn web_host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.');
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// The host a link's text reads as, when the text is one web address or
/// domain such as `github.com/acme` or `https://example.org`. The address is
/// read as the link itself is, so the two can be compared.
fn label_host(label: &str) -> Option<String> {
    // Nobody sees these, so they do not make it another text.
    let label: String = label.chars().filter(|c| !is_invisible(*c)).collect();
    let around = |c: char| c.is_whitespace() || "()[]<>{}\"'“”‘’«».,;:!".contains(c);
    let label = label.trim_matches(around);
    let has_scheme = ["http:", "https:"].iter().any(|scheme| {
        label
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    // Only the site is read, so that nothing after it can make it unreadable.
    let site = if has_scheme {
        // The browser takes any number of slashes here, either way round.
        let rest = label.split_once(':')?.1.trim_start_matches(['/', '\\']);
        let site = until_path(rest.split_whitespace().next()?);
        // What comes before an @ there is a name to sign in with.
        site.rsplit_once('@').map_or(site, |(_, site)| site)
    } else if label.contains(char::is_whitespace) || until_path(label).contains('@') {
        // Words, or an email address.
        return None;
    } else {
        until_path(label)
    };
    let host = web_host(&format!("https://{}", site.split(':').next()?))?;
    let (_, top) = host.rsplit_once('.')?;
    let is_domain =
        top.starts_with("xn--") || (top.len() >= 2 && top.chars().all(char::is_alphabetic));
    is_domain.then_some(host)
}

/// An address without a scheme, up to where its path starts.
fn until_path(address: &str) -> &str {
    address
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or(address)
}

/// Whether a character takes no room, such as a zero-width space or a mark
/// that turns the direction of the text.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// One host is the other or a subdomain of it: `docs.github.com` is
/// `github.com`'s.
fn same_site(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: &str = "https://chat.example.com";

    const TEAMS: &[&str] = &["matty", "design-guild"];

    fn go(url: &str) -> LinkTarget {
        route(url, Some(SERVER), TEAMS)
    }

    #[test]
    fn entities_and_this_servers_links_open_inside() {
        let post = "8xk4f1qjtbyzjm7ffwz3ipk3ya";
        let permalink = LinkTarget::Permalink {
            post_id: post.into(),
        };
        let channel = |team: Option<&str>, name: &str| LinkTarget::Channel {
            team: team.map(Into::into),
            name: name.into(),
        };
        let add = LinkTarget::AddToChannel {
            channel_id: "c1".into(),
            user_ids: vec!["u1".into(), "u2".into()],
        };
        let ana = || LinkTarget::User("ana".into());
        // A team the user is not in: the browser shows it.
        let other = format!("{SERVER}/other/channels/reviews");
        for (url, target) in [
            ("matty://channel/town-square", channel(None, "town-square")),
            ("matty://user/ana", ana()),
            (
                "matty://hashtag/release",
                LinkTarget::Hashtag("release".into()),
            ),
            ("matty://special/here", LinkTarget::Nothing),
            ("matty://emoji/tada", LinkTarget::Nothing),
            ("matty://user/", LinkTarget::Nothing),
            ("matty://add-to-channel/c1/u1,u2", add),
            ("matty://add-to-channel/c1/", LinkTarget::Nothing),
            (
                format!("{SERVER}/matty/pl/{post}").as_str(),
                permalink.clone(),
            ),
            // Any team: the post id alone finds the post.
            (
                format!("{SERVER}/elsewhere/pl/{post}?x=1#y").as_str(),
                permalink,
            ),
            (
                format!("{SERVER}/design-guild/channels/reviews").as_str(),
                channel(Some("design-guild"), "reviews"),
            ),
            (format!("{SERVER}/matty/messages/@ana").as_str(), ana()),
            // A copied app link (#2446), here and to another server.
            ("mattermost://chat.example.com/matty/messages/@ana", ana()),
            (
                "mattermost://chat.example.org/matty/messages/@ana",
                LinkTarget::External("mattermost://chat.example.org/matty/messages/@ana".into()),
            ),
            (other.as_str(), LinkTarget::External(other.clone())),
        ] {
            assert_eq!(go(url), target, "{url}");
        }
    }

    #[test]
    fn a_server_under_a_path() {
        let server = "https://example.com/mattermost/";
        assert_eq!(
            route(
                "https://example.com/mattermost/matty/pl/abc123",
                Some(server),
                TEAMS
            ),
            LinkTarget::Permalink {
                post_id: "abc123".into()
            }
        );
        let outside = "https://example.com/matty/pl/abc123";
        assert_eq!(
            route(outside, Some(server), TEAMS),
            LinkTarget::External(outside.into())
        );
    }

    #[test]
    fn everything_else_opens_in_the_browser() {
        for url in [
            "https://github.com/karyalabs/matty",
            "http://chat.example.com/matty/pl/abc",
            "https://chat.example.com:8443/matty/pl/abc",
            "https://chat.example.com/matty/pl/abc/extra",
            "https://chat.example.com/matty/pl/a%20b",
            "https://chat.example.com/matty/messages/ana",
            "https://chat.example.com/matty/messages/@",
            "https://chat.example.com/elsewhere",
            "https://chat.example.com/elsewhere/threads",
            "https://chat.example.com/elsewhere/messages/ana__ben",
            // Pages of the server that are not a conversation stay in the browser.
            "https://chat.example.com/admin_console/user_management/users",
            "https://chat.example.com/matty/boards",
            "https://chat.example.com/matty/recaps",
            "https://chat.example.com/matty/drafts",
            "https://chat.example.com/matty/integrations",
            "https://chat.example.com/matty/emoji",
            "https://chat.example.com/plug/link-preview",
            "https://chat.example.com/login",
            "https://chat.example.com/login/sso",
            "https://chat.example.com/signup",
            "https://chat.example.com/_redirect/integrations/xyz",
            "https://chat.example.com/help",
            "https://chat.example.com/_popout",
            "mailto:ana@example.com",
        ] {
            assert_eq!(go(url), LinkTarget::External(url.into()), "{url}");
        }
        // Signed out: no server to compare with.
        let link = "https://chat.example.com/matty/pl/abc";
        assert_eq!(route(link, None, TEAMS), LinkTarget::External(link.into()));
    }
    #[test]
    fn every_web_app_shape() {
        let hash = "0a4d55a8d778e5022fab701977c5d840bbc486d0";
        let post = "8xk4f1qjtbyzjm7ffwz3ipk3ya";
        let permalink = |post: &str| LinkTarget::Permalink {
            post_id: post.into(),
        };
        let group = |users: &[&str]| LinkTarget::GroupMessage {
            team: "matty".into(),
            users: users.iter().map(|user| (*user).to_owned()).collect(),
        };
        let table = [
            // Notification emails write the server's redirect, not the post's page.
            (format!("{SERVER}/_redirect/pl/{post}"), permalink(post)),
            (format!("{SERVER}/matty/pl/{post}"), permalink(post)),
            (
                format!("{SERVER}/matty/pl/{post}?view=citation"),
                permalink(post),
            ),
            (
                format!("{SERVER}/matty/channels/reviews"),
                LinkTarget::Channel {
                    team: Some("matty".into()),
                    name: "reviews".into(),
                },
            ),
            (
                format!("{SERVER}/matty/messages/@ana"),
                LinkTarget::User("ana".into()),
            ),
            (
                format!("{SERVER}/matty/messages/ana__ben"),
                group(&["ana", "ben"]),
            ),
            // A group message as the web app's own address names it.
            (
                format!("{SERVER}/matty/messages/{hash}"),
                LinkTarget::Channel {
                    team: Some("matty".into()),
                    name: hash.into(),
                },
            ),
            (
                format!("{SERVER}/matty/messages/ana__ben__cy.dot"),
                group(&["ana", "ben", "cy.dot"]),
            ),
            // The same group message through the other word the web app writes.
            (
                format!("{SERVER}/matty/channels/ana__ben"),
                group(&["ana", "ben"]),
            ),
            (
                format!("{SERVER}/matty/channels/ana__ben__cy.dot"),
                group(&["ana", "ben", "cy.dot"]),
            ),
            (
                format!("{SERVER}/matty/threads"),
                LinkTarget::Threads {
                    team: "matty".into(),
                },
            ),
            (
                format!("{SERVER}/matty"),
                LinkTarget::Home {
                    team: "matty".into(),
                },
            ),
            (
                format!("{SERVER}/matty/"),
                LinkTarget::Home {
                    team: "matty".into(),
                },
            ),
            // The server's own page, in both spellings and over both schemes.
            (SERVER.to_owned(), LinkTarget::ServerHome),
            (format!("{SERVER}/"), LinkTarget::ServerHome),
        ];
        for (url, target) in table {
            assert_eq!(go(&url), target, "{url}");
        }
        // The server's own page needs no team names.
        for url in [SERVER.to_owned(), format!("{SERVER}/")] {
            assert!(opens_on(&url, SERVER), "{url}");
        }
        // Without the team names, as for a link to another saved server,
        // only the shapes a post, channel or message page has are known;
        // a team's home or threads page looks like any other page.
        for url in [
            format!("{SERVER}/_redirect/pl/{post}"),
            format!("{SERVER}/matty/pl/{post}"),
            format!("{SERVER}/matty/channels/reviews"),
            format!("{SERVER}/matty/messages/@ana"),
            format!("{SERVER}/matty/messages/ana__ben"),
            format!("{SERVER}/matty/channels/ana__ben"),
        ] {
            assert!(opens_on(&url, SERVER), "{url}");
        }
        for url in [format!("{SERVER}/matty"), format!("{SERVER}/matty/threads")] {
            assert!(!opens_on(&url, SERVER), "{url}");
        }
        // The same pages in a team the user is not in: the browser shows them.
        for url in [
            format!("{SERVER}/elsewhere"),
            format!("{SERVER}/elsewhere/threads"),
            format!("{SERVER}/elsewhere/messages/ana__ben"),
        ] {
            assert_eq!(go(&url), LinkTarget::External(url.clone()), "{url}");
        }
    }

    #[test]
    fn a_label_is_read_as_the_link_is() {
        let link = "https://elsewhere.example/login";
        for label in [
            "github.com",
            "GitHub.com/acme",
            "HTTPS://github.com",
            "https://github.com sign in",
            "git\u{200b}hub.com",
            "\u{202a}github.com\u{202c}",
            "(github.com)",
            "github.com.",
            "github.com\\acme",
            "github。com",
            "www.github.com:443",
            "github.com:99999",
            "github.com:acme/repo",
            "https://github.com:acme/repo",
            "github.com/@acme",
            "github.com?by=@acme",
            "https://ada@github.com/acme",
            "https:///github.com",
            "https:\\\\github.com",
            "https:github.com",
        ] {
            let found = mismatch(label, link).map(|found| (found.shown, found.real));
            let sites = ("github.com".to_owned(), "elsewhere.example".to_owned());
            assert_eq!(found, Some(sites), "{label}");
        }
        for (label, link) in [
            ("sign in at github.com", link),
            ("v1.2", link),
            ("1.2.3", link),
            ("ada@example.org", link),
            ("", link),
            ("bücher.example", "https://bücher.example/new"),
            ("docs.github.com", "https://github.com./docs"),
            // Files and products named with a dot.
            (
                "main.rs",
                "https://github.com/acme/app/blob/main/src/main.rs#L5",
            ),
            (
                "main.rs:5",
                "https://github.com/acme/app/blob/main/src/main.rs#L5",
            ),
            (
                "README.md",
                "https://github.com/acme/app/blob/main/README.md",
            ),
            ("Node.js", "https://nodejs.org/en"),
            ("release_notes.md", link),
            ("“client.connect()”,", link),
            ("report.pdf", "https://files.example.com/d/8f2a"),
        ] {
            assert_eq!(mismatch(label, link), None, "{label}");
        }
    }

    #[test]
    fn a_site_whose_ending_is_also_a_files_is_still_a_site() {
        let link = "https://elsewhere.example/login";
        for (label, link) in [
            ("acme.rs", link),
            ("acme.rs", "https://elsewhere.example/acme.rs"),
            ("acme.com.pdf", link),
            ("www.acme.rs", "https://elsewhere.example/www.acme.rs"),
            ("https://acme.rs", "https://elsewhere.example/acme.rs"),
            ("acme.rs/login", "https://elsewhere.example/acme.rs"),
            ("github.com", "https://elsewhere.example/github.com"),
            ("my_team.acme.rs", link),
            ("acme.rs/login()", link),
        ] {
            assert!(mismatch(label, link).is_some(), "{label}");
        }
    }

    #[test]
    fn openings() {
        let channel = |kind: &str, team: &str, delete_at: i64| Channel {
            kind: kind.into(),
            team_id: team.into(),
            delete_at,
            ..Default::default()
        };
        for (kind, team, delete_at, member, shown, expected) in [
            ("O", "t1", 0, true, true, Opening::Open),
            ("O", "t1", 0, false, true, Opening::Join),
            ("O", "t3", 0, false, false, Opening::OtherTeam),
            ("P", "t1", 0, false, true, Opening::Closed),
            ("O", "t1", 5, false, true, Opening::Closed),
            ("D", "", 0, false, true, Opening::Closed),
        ] {
            let channel = channel(kind, team, delete_at);
            assert_eq!(opening(&channel, member, shown), expected, "{channel:?}");
        }
    }
}
