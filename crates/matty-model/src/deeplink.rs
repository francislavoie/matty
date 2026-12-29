//! Links the system hands Matty: `matty://` and `mattermost://` addresses of
//! a server's page, and which of the user's servers one belongs to. The
//! desktop and the phone app read them here.

/// A link Matty knows what to do with.
#[derive(Clone, PartialEq, Eq)]
pub enum DeepLink {
    /// The end of the browser SSO flow: the server sent the browser to
    /// `{server}/login/desktop`, which handed off to
    /// `mattermost://{host}/login/desktop?client_token=…&server_token=…`.
    SsoCallback {
        /// The token Matty put in the login URL, to match against the
        /// outstanding one.
        client_token: String,
        /// The short-lived token for `users/login/desktop_token`.
        server_token: String,
    },
    /// A page of the server at `host`: `path` is its path there, such as
    /// `/team/pl/{post_id}` or `/team/channels/{name}`.
    Page {
        /// The server's host, with its port when the link gave one.
        host: String,
        /// The page's path, starting with `/`.
        path: String,
    },
    /// A page addressed as the web app addresses it, `https://host/path`:
    /// the OS hands it over when Matty's bundle declares the scheme and
    /// is the default browser, and the command line takes it. It opens
    /// like [`Self::Page`] when `host` is the server shown or a saved
    /// one, and in the browser otherwise: a page of any other site is not
    /// Matty's to show.
    WebPage {
        /// The server's host, with its port when the address gave one.
        host: String,
        /// The page's path, starting with `/`.
        path: String,
        /// The address itself, for the browser when it is not a server's.
        url: String,
    },
    /// One of `matty-markdown`'s entity links, such as
    /// `matty://channel/town-square`, opened from outside Matty.
    Entity(String),
}

/// Never prints the tokens: they sign someone in for about three minutes.
impl std::fmt::Debug for DeepLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeepLink::SsoCallback { .. } => f.write_str("SsoCallback { .. }"),
            DeepLink::Page { host, path } => f
                .debug_struct("Page")
                .field("host", host)
                .field("path", path)
                .finish(),
            DeepLink::WebPage { host, path, .. } => f
                .debug_struct("WebPage")
                .field("host", host)
                .field("path", path)
                .finish(),
            DeepLink::Entity(link) => f.debug_tuple("Entity").field(link).finish(),
        }
    }
}

/// The schemes the server's `/login/desktop` page hands off to: the dev one
/// for `dev-` client tokens.
const SSO_SCHEMES: [&str; 2] = ["mattermost", "mattermost-dev"];

/// The schemes that open a page: Matty's own and the Mattermost desktop
/// app's, each with its dev twin, which the dev bundle registers.
const PAGE_SCHEMES: [&str; 4] = ["matty", "matty-dev", "mattermost", "mattermost-dev"];
/// The schemes a web address has: a page of a server when its host says
/// so, and any other site's page otherwise.
const WEB_SCHEMES: [&str; 2] = ["http", "https"];

/// The kinds of `matty://{kind}/{value}` entity link, which `matty://`
/// shares with server pages.
const ENTITY_KINDS: [&str; 3] = ["channel", "user", "hashtag"];

impl DeepLink {
    /// Reads `link`, or `None` when it is not one Matty handles.
    pub fn parse(link: &str) -> Option<Self> {
        let url = url::Url::parse(link.trim()).ok()?;
        let scheme = url.scheme();
        // The SSO hand-off, when Matty is the browser the server's
        // `/login/desktop` page sends it to; then sign-in ends here, without
        // the browser first.
        if let Some(callback) = Self::sso_callback(&url)
            && (WEB_SCHEMES.contains(&scheme) || SSO_SCHEMES.contains(&scheme))
        {
            return Some(callback);
        }
        // The server's SSO page with a token missing is a broken hand-off:
        // nothing to open, over the SSO schemes.
        if Self::sso_callback(&url).is_none()
            && SSO_SCHEMES.contains(&scheme)
            && url.path().trim_end_matches('/').ends_with("/login/desktop")
        {
            return None;
        }
        if WEB_SCHEMES.contains(&scheme) {
            return Self::web_page(&url);
        }
        if !PAGE_SCHEMES.contains(&scheme) {
            return None;
        }
        Self::page(&url)
    }

    /// The tokens of the server's `/login/desktop` page, when `url` carries
    /// both. The server may live under a subpath: `/team/login/desktop`.
    fn sso_callback(url: &url::Url) -> Option<Self> {
        if !url.path().trim_end_matches('/').ends_with("/login/desktop") {
            return None;
        }
        let mut client_token = None;
        let mut server_token = None;
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "client_token" => client_token = Some(value.into_owned()),
                "server_token" => server_token = Some(value.into_owned()),
                _ => {}
            }
        }
        let client_token = client_token.filter(|token| !token.is_empty())?;
        let server_token = server_token.filter(|token| !token.is_empty())?;
        Some(DeepLink::SsoCallback {
            client_token,
            server_token,
        })
    }

    /// A server page or, for `matty://`, an entity link.
    fn page(url: &url::Url) -> Option<Self> {
        // Hosts of non-special schemes keep their case.
        let host = url.host_str().filter(|host| !host.is_empty())?;
        let host = host.to_ascii_lowercase();
        let path = url.path();
        let matty = url.scheme().starts_with("matty");
        if path.trim_matches('/').is_empty() {
            // `matty://channel/` names nothing; `matty://{server}/` is the
            // server's own page (#2458). A `mattermost://` link with no page
            // is the desktop app's to open, so it is not read here.
            if !matty || ENTITY_KINDS.contains(&host.as_str()) {
                return None;
            }
            let (host, path) = page_parts(url)?;
            return Some(DeepLink::Page { host, path });
        }
        if matty && ENTITY_KINDS.contains(&host.as_str()) {
            let value = path.trim_matches('/');
            return Some(DeepLink::Entity(format!("matty://{host}/{value}")));
        }
        let (host, path) = page_parts(url)?;
        Some(DeepLink::Page { host, path })
    }
    /// A web address: its host and path as [`Self::page`] reads them, a
    /// bare one included, with the address itself for the browser.
    fn web_page(url: &url::Url) -> Option<Self> {
        let (host, path) = page_parts(url)?;
        Some(DeepLink::WebPage {
            host,
            path,
            url: url.to_string(),
        })
    }
}

/// The page's host, lowercased and with its port when the address gave
/// one, and its path.
fn page_parts(url: &url::Url) -> Option<(String, String)> {
    let host = url.host_str().filter(|host| !host.is_empty())?;
    let host = host.to_ascii_lowercase();
    let host = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    };
    Some((host, url.path().to_owned()))
}

/// The `mattermost://` form of `web`, a page's web address on its server:
/// what [`DeepLink::parse`] reads back. It opens the page in Matty or the
/// Mattermost desktop app rather than in the browser (#2446).
pub fn app_link(web: &str) -> String {
    match web
        .strip_prefix("https://")
        .or_else(|| web.strip_prefix("http://"))
    {
        Some(page) => format!("mattermost://{page}"),
        None => web.to_owned(),
    }
}

/// The address of `path` on `server`, for [`crate::links::route`], when
/// `host` is that server's host; `None` for a link to another server. A
/// path without the server's subpath gets it: links from the desktop app
/// leave it out.
pub fn page_url(host: &str, path: &str, server: &str) -> Option<String> {
    let mut url = url::Url::parse(server).ok()?;
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => {
            (name, port.parse::<u16>().ok())
        }
        _ => (host, None),
    };
    let same_host = url
        .host_str()
        .is_some_and(|server| server.eq_ignore_ascii_case(name));
    if !same_host || port.is_some_and(|port| Some(port) != url.port_or_known_default()) {
        return None;
    }
    let base = url.path().trim_end_matches('/').to_owned();
    let under_base = path == base || path.starts_with(&format!("{base}/"));
    let path = if base.is_empty() || under_base {
        path.to_owned()
    } else {
        format!("{base}{path}")
    };
    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

/// Where a `matty://` or `mattermost://` page link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageServer {
    /// On the server shown: `url` is the page's address there.
    Shown(String),
    /// On the `index`th saved server, once it is shown: `url` is the page's
    /// address there.
    Saved {
        /// The server's place in the saved servers.
        index: usize,
        /// The page's address on that server.
        url: String,
    },
    /// On a server Matty has not saved: `address` is what the Add server
    /// card starts with, the link's host and port.
    Unsaved {
        /// The host, with its port when the link gave one.
        address: String,
    },
}

/// Where the page at `path` on `host` opens. `shown` is the address of the
/// server shown, if any, and `saved` those of the saved servers, in order.
/// When more than one server lives on `host`, as under subpaths, the one
/// whose subpath the link's path starts with wins; then the shown one.
pub fn page_server(host: &str, path: &str, shown: Option<&str>, saved: &[&str]) -> PageServer {
    let mut best: Option<(usize, PageServer)> = None;
    let candidates = shown.map(|server| (None, server)).into_iter().chain(
        saved
            .iter()
            .enumerate()
            .map(|(i, server)| (Some(i), *server)),
    );
    for (index, server) in candidates {
        let Some(url) = page_url(host, path, server) else {
            continue;
        };
        let fit = subpath_fit(path, server);
        if best.as_ref().is_some_and(|(best, _)| *best >= fit) {
            continue;
        }
        let place = match index {
            None => PageServer::Shown(url),
            Some(index) => PageServer::Saved { index, url },
        };
        best = Some((fit, place));
    }
    match best {
        Some((_, place)) => place,
        None => PageServer::Unsaved {
            address: host.to_owned(),
        },
    }
}

/// How much of `path` the server's subpath covers: its length when the
/// path starts with it, else nothing.
fn subpath_fit(path: &str, server: &str) -> usize {
    let Ok(url) = url::Url::parse(server) else {
        return 0;
    };
    let base = url.path().trim_end_matches('/');
    if !base.is_empty() && (path == base || path.starts_with(&format!("{base}/"))) {
        base.len()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{LinkTarget, route};

    fn callback(client: &str, server: &str) -> Option<DeepLink> {
        Some(DeepLink::SsoCallback {
            client_token: client.into(),
            server_token: server.into(),
        })
    }

    /// #2446: a copied app link leads back to the page it was made from.
    #[test]
    fn an_app_link_opens_its_page() {
        for (server, page) in [
            ("https://chat.example.com", "/core/pl/abc"),
            ("http://localhost:8065/", "/core/messages/@ada.lovelace"),
            ("https://example.com/chat", "/core/channels/town-square"),
        ] {
            let web = format!("{}{page}", server.trim_end_matches('/'));
            let link = app_link(&web);
            assert!(link.starts_with("mattermost://"), "{link}");
            let Some(DeepLink::Page { host, path }) = DeepLink::parse(&link) else {
                panic!("{link} is not a page");
            };
            assert_eq!(page_url(&host, &path, server), Some(web));
        }
    }

    #[test]
    fn reads_the_sso_hand_off() {
        assert_eq!(
            DeepLink::parse(
                "mattermost://chat.example.com/login/desktop?client_token=abc&server_token=xyz"
            ),
            callback("abc", "xyz")
        );
        assert_eq!(
            DeepLink::parse(
                "mattermost-dev://chat.example.com:8065/login/desktop?server_token=xyz&client_token=dev-abc&isDesktopDev=true"
            ),
            callback("dev-abc", "xyz")
        );
        assert_eq!(
            DeepLink::parse(
                "mattermost://example.com/mm/login/desktop/?client_token=a%2Bb&server_token=z"
            ),
            callback("a+b", "z")
        );
    }

    #[test]
    fn reads_the_sso_hand_off_over_https_too() {
        let tokens = |link: &str| match DeepLink::parse(link) {
            Some(DeepLink::SsoCallback {
                client_token,
                server_token,
            }) => Some((client_token, server_token)),
            _ => None,
        };
        let expected = Some(("a".into(), "b".into()));
        assert_eq!(
            tokens("https://chat.example.com/login/desktop?client_token=a&server_token=b"),
            expected
        );
        assert_eq!(
            tokens("https://chat.example.com/team/login/desktop?client_token=a&server_token=b"),
            expected
        );
        assert_eq!(
            tokens("mattermost://chat.example.com/login/desktop?client_token=a&server_token=b"),
            expected
        );
        // The page without both tokens is a page, as before.
        assert_eq!(
            DeepLink::parse("https://chat.example.com/login/desktop?client_token=a"),
            Some(DeepLink::WebPage {
                host: "chat.example.com".into(),
                path: "/login/desktop".into(),
                url: "https://chat.example.com/login/desktop?client_token=a".into(),
            })
        );
    }
    #[test]
    fn ignores_what_it_does_not_know() {
        for link in [
            "",
            "not a url",
            "slack://chat.example.com/login/desktop?client_token=a&server_token=b",
            "mattermost://chat.example.com/login/desktop?client_token=a",
            "mattermost://chat.example.com/login/desktop?client_token=&server_token=b",
            "mattermost://",
            "mattermost://chat.example.com",
            "matty:no-host",
            "file:///team/pl/abc",
        ] {
            assert_eq!(DeepLink::parse(link), None, "{link}");
        }
    }

    /// #2458: the server's own page, over `matty://`, is a page of the
    /// server, as over `https`; `matty://channel/` still names nothing.
    #[test]
    fn the_servers_own_page_over_matty_is_a_page() {
        let server = "https://chat.example.com";
        assert_eq!(
            DeepLink::parse("matty://chat.example.com"),
            page("chat.example.com", "")
        );
        assert_eq!(
            DeepLink::parse("matty://chat.example.com/"),
            page("chat.example.com", "/")
        );
        // Either way the server's own address, which opens the team on
        // screen.
        for path in ["", "/"] {
            assert_eq!(
                page_url("chat.example.com", path, server).as_deref(),
                Some("https://chat.example.com/")
            );
        }
        assert_eq!(DeepLink::parse("matty://channel/"), None);
        // The desktop app's own link with no page is not Matty's.
        assert_eq!(DeepLink::parse("mattermost://chat.example.com"), None);
        assert_eq!(DeepLink::parse("mattermost://chat.example.com/"), None);
    }

    fn page(host: &str, path: &str) -> Option<DeepLink> {
        Some(DeepLink::Page {
            host: host.into(),
            path: path.into(),
        })
    }

    #[test]
    fn reads_server_pages_and_entities() {
        assert_eq!(
            DeepLink::parse("mattermost://chat.example.com/team/pl/abc123"),
            page("chat.example.com", "/team/pl/abc123")
        );
        assert_eq!(
            DeepLink::parse("matty://Chat.Example.com:8065/team/channels/town-square?x=1"),
            page("chat.example.com:8065", "/team/channels/town-square")
        );
        assert_eq!(
            DeepLink::parse("matty-dev://example.com/mm/team/pl/abc"),
            page("example.com", "/mm/team/pl/abc")
        );
        assert_eq!(
            DeepLink::parse("mattermost://h/login/desktopx?client_token=a&server_token=b"),
            page("h", "/login/desktopx")
        );
        // Only mattermost:// carries the SSO hand-off.
        assert_eq!(
            DeepLink::parse("matty://h/login/desktop?client_token=a&server_token=b"),
            page("h", "/login/desktop")
        );
        assert_eq!(
            DeepLink::parse("matty://channel/town-square"),
            Some(DeepLink::Entity("matty://channel/town-square".into()))
        );
        assert_eq!(
            DeepLink::parse("matty://user/ana/"),
            Some(DeepLink::Entity("matty://user/ana".into()))
        );
        // mattermost:// has no entity links: that is a server named channel.
        assert_eq!(
            DeepLink::parse("mattermost://channel/town-square"),
            page("channel", "/town-square")
        );
    }

    #[test]
    fn pages_land_on_the_signed_in_server_only() {
        let server = "https://chat.example.com";
        assert_eq!(
            page_url("chat.example.com", "/team/pl/abc", server).as_deref(),
            Some("https://chat.example.com/team/pl/abc")
        );
        assert_eq!(
            page_url("CHAT.example.com:443", "/team/pl/abc", server).as_deref(),
            Some("https://chat.example.com/team/pl/abc")
        );
        assert_eq!(page_url("chat.example.com:8065", "/t/pl/a", server), None);
        assert_eq!(page_url("other.example.com", "/t/pl/a", server), None);
        // A server under a subpath, with or without it in the link.
        let sub = "http://example.com:8065/mm/";
        assert_eq!(
            page_url("example.com:8065", "/mm/team/pl/abc", sub).as_deref(),
            Some("http://example.com:8065/mm/team/pl/abc")
        );
        assert_eq!(
            page_url("example.com", "/team/pl/abc", sub).as_deref(),
            Some("http://example.com:8065/mm/team/pl/abc")
        );
        assert_eq!(page_url("example.com", "/t/pl/a", "not a url"), None);
    }

    /// A deep link reaches `links::route` as the same link in a message.
    #[test]
    fn pages_route_like_links_in_messages() {
        let server = "https://chat.example.com/mm";
        let open = |link: &str| match DeepLink::parse(link)? {
            DeepLink::Page { host, path } => {
                let url = page_url(&host, &path, server)?;
                Some(route(&url, Some(server), &["team"]))
            }
            DeepLink::Entity(url) => Some(route(&url, Some(server), &["team"])),
            DeepLink::WebPage { url, .. } => Some(route(&url, Some(server), &["team"])),
            DeepLink::SsoCallback { .. } => None,
        };
        assert_eq!(
            open("mattermost://chat.example.com/team/pl/abc123"),
            Some(LinkTarget::Permalink {
                post_id: "abc123".into(),
            })
        );
        assert_eq!(
            open("matty://chat.example.com/mm/team/channels/town-square"),
            Some(LinkTarget::Channel {
                team: Some("team".into()),
                name: "town-square".into(),
            })
        );
        assert_eq!(
            open("matty://user/ana"),
            Some(LinkTarget::User("ana".into()))
        );
        assert_eq!(open("matty://elsewhere.example.com/team/pl/abc"), None);
        assert_eq!(
            open("matty://chat.example.com/team/threads/abc"),
            Some(LinkTarget::External(
                "https://chat.example.com/mm/team/threads/abc".into()
            ))
        );
    }

    fn web(url: &str, host: &str, path: &str) -> Option<DeepLink> {
        Some(DeepLink::WebPage {
            host: host.into(),
            path: path.into(),
            url: url.into(),
        })
    }

    #[test]
    fn reads_web_addresses_like_pages() {
        assert_eq!(
            DeepLink::parse("https://chat.example.com/team/pl/abc123"),
            web(
                "https://chat.example.com/team/pl/abc123",
                "chat.example.com",
                "/team/pl/abc123"
            )
        );
        assert_eq!(
            DeepLink::parse("http://localhost:8065/mm/team/channels/town-square"),
            web(
                "http://localhost:8065/mm/team/channels/town-square",
                "localhost:8065",
                "/mm/team/channels/town-square"
            )
        );
        // The default port is the host's own, and a bare address is a page.
        assert_eq!(
            DeepLink::parse("https://Chat.Example.com:443/"),
            web("https://chat.example.com/", "chat.example.com", "/")
        );
        // Other schemes, and no scheme, stay out.
        assert_eq!(
            DeepLink::parse("ftp://chat.example.com/team/pl/abc123"),
            None
        );
        assert_eq!(DeepLink::parse("chat.example.com/team/pl/abc123"), None);
    }
}
