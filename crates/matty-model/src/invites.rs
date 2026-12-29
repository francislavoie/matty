//! Invites to a team: the links people paste, and the addresses they type.

/// What an invite link the user pasted names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InviteLink {
    /// An invite for this server: its `id`.
    Invite(String),
    /// A link to another server, by host and unusual port.
    OtherServer(String),
    /// Not an invite link.
    Invalid,
}

/// Reads a pasted invite link, such as
/// `https://chat.example.com/signup_user_complete/?id=…`, against the
/// shown server's address and its `SiteURL`, which it makes such links with.
/// A bare invite id is taken as it is.
pub fn invite_link(text: &str, server: &str, site_url: Option<&str>) -> InviteLink {
    let text = text.trim();
    let bare = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
    if bare(text) {
        return InviteLink::Invite(text.to_owned());
    }
    let Ok(link) = url::Url::parse(text) else {
        return InviteLink::Invalid;
    };
    let id = link.query_pairs().find(|(key, _)| key == "id");
    let Some((_, id)) = id.filter(|(_, id)| bare(id)) else {
        return InviteLink::Invalid;
    };
    // The host, and the port when it isn't the scheme's usual one.
    let place = |url: &url::Url| {
        let host = url.host_str()?.to_owned();
        Some(
            url.port()
                .map_or(host.clone(), |port| format!("{host}:{port}")),
        )
    };
    let host = place(&link).unwrap_or_default();
    let of = |address: &str| url::Url::parse(address).ok().as_ref().and_then(place);
    let is_link = |address: String| address.eq_ignore_ascii_case(&host);
    let is_here = of(server).is_none_or(is_link) || site_url.and_then(of).is_some_and(is_link);
    if is_here {
        InviteLink::Invite(id.into_owned())
    } else {
        InviteLink::OtherServer(host)
    }
}

/// Whether a link anywhere is an invite to a team of this server, which
/// [`invite_link`] reads.
pub fn is_invite(url: &str, server: &str, site_url: Option<&str>) -> bool {
    url.split(['?', '#']).next().is_some_and(|page| {
        page.trim_end_matches('/')
            .ends_with("/signup_user_complete")
    }) && matches!(invite_link(url, server, site_url), InviteLink::Invite(_))
}

/// The addresses in a comma or space separated list that look like email
/// addresses.
pub fn email_list(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|part| {
            part.split_once('@')
                .is_some_and(|(user, host)| !user.is_empty() && host.contains('.'))
        })
        .map(str::to_owned)
        .collect()
}

/// The link that lets anyone who has it join a team, from the team's
/// `invite_id`.
pub fn link_for(server: &str, invite_id: &str) -> String {
    let server = server.trim_end_matches('/');
    format!("{server}/signup_user_complete/?id={invite_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_invites_take_only_addresses() {
        assert_eq!(
            email_list("ada@example.com, sam@example.org;bad, @x.y lena@host"),
            ["ada@example.com", "sam@example.org"]
        );
    }

    #[test]
    fn only_invites_of_this_server_open_as_one() {
        let is = |url| is_invite(url, "https://chat.example.com", None);
        assert!(is(
            "https://chat.example.com/signup_user_complete/?id=abc123"
        ));
        assert!(!is(
            "https://chat.example.com/signup_user_complete/?d=x&t=y"
        ));
        assert!(!is(
            "https://chat.example.com/dev/channels/random?id=abc123"
        ));
        assert!(!is(
            "https://other.example.org/signup_user_complete/?id=abc123"
        ));
        assert!(!is("abc123"));
    }

    #[test]
    fn invite_links_name_their_invite_on_this_server() {
        let server = "https://chat.example.com";
        assert_eq!(
            invite_link(
                "https://chat.example.com/signup_user_complete/?id=abc123XYZ",
                server,
                None
            ),
            InviteLink::Invite("abc123XYZ".into())
        );
        assert_eq!(
            invite_link("  abc123  ", server, None),
            InviteLink::Invite("abc123".into()),
            "a bare invite id works too"
        );
        assert_eq!(
            invite_link(
                "https://other.example.org/signup_user_complete/?id=abc",
                server,
                None
            ),
            InviteLink::OtherServer("other.example.org".into())
        );
        assert_eq!(
            invite_link("https://chat.example.com/town-square", server, None),
            InviteLink::Invalid
        );
        assert_eq!(invite_link("not a link", server, None), InviteLink::Invalid);
    }

    #[test]
    fn an_invite_link_on_another_port_is_for_another_server() {
        let id = |host: &str| format!("{host}/signup_user_complete/?id=abc123");
        let here = "https://chat.example.com:8443";
        assert_eq!(
            invite_link(&id("https://chat.example.com:9443"), here, None),
            InviteLink::OtherServer("chat.example.com:9443".into())
        );
        assert_eq!(
            invite_link(&id("https://chat.example.com"), here, None),
            InviteLink::OtherServer("chat.example.com".into())
        );
        assert_eq!(
            invite_link(&id(here), here, None),
            InviteLink::Invite("abc123".into())
        );
        // The usual port, written out or not, and with or without https.
        for link in ["https://chat.example.com:443", "http://chat.example.com"] {
            assert_eq!(
                invite_link(&id(link), "https://chat.example.com", None),
                InviteLink::Invite("abc123".into())
            );
        }
    }

    #[test]
    fn a_link_made_with_the_site_url_is_for_this_server() {
        let link = "https://chat.lan/signup_user_complete/?id=abc123";
        let (here, site) = ("http://chat.lan:8065", Some("https://chat.lan"));
        assert_eq!(
            invite_link(link, here, site),
            InviteLink::Invite("abc123".into())
        );
        let other = "https://chat.lan:9000/signup_user_complete/?id=abc123";
        assert_eq!(
            invite_link(other, here, site),
            InviteLink::OtherServer("chat.lan:9000".into())
        );
    }
}
