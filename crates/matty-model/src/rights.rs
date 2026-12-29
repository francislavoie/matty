//! What the user may do in a channel or a team, from the permissions their
//! channel, team and system roles grant.

use std::collections::{HashMap, HashSet};

use matty_api::capabilities::MoveThreads;
use matty_api::models::{ChannelMember, Role, TeamMember};

/// The name of the channel every team has, Town Square. Everyone in the team
/// is in it, and the server lets nobody leave, archive or convert it.
pub const DEFAULT_CHANNEL: &str = "town-square";

/// The user's roles, and what each role allows.
#[derive(Clone, Debug, Default)]
pub struct Roles {
    /// Those on the whole server.
    own: Vec<String>,
    /// The user's team memberships by team, once known.
    teams: Option<HashMap<String, TeamMember>>,
    permissions: HashMap<String, Vec<String>>,
    asked: HashSet<String>,
    asked_teams: bool,
}

/// What to ask the server for, to know what the user may do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unknown {
    /// The user's team memberships.
    pub teams: bool,
    /// The permissions of these roles.
    pub roles: Vec<String>,
}

impl Roles {
    /// Takes the `roles` of the user's own profile. Whether they changed.
    pub fn know_own(&mut self, roles: &str) -> bool {
        let roles: Vec<String> = roles.split_whitespace().map(str::to_owned).collect();
        std::mem::replace(&mut self.own, roles) != self.own
    }

    /// Takes the user's team memberships.
    pub fn know_teams(&mut self, members: &[TeamMember]) {
        let members = members.iter().filter(|member| member.delete_at == 0);
        self.teams = Some(
            members
                .map(|member| (member.team_id.clone(), member.clone()))
                .collect(),
        );
    }

    /// Takes what roles allow.
    pub fn know(&mut self, roles: &[Role]) {
        self.permissions.extend(
            roles
                .iter()
                .map(|role| (role.name.clone(), role.permissions.clone())),
        );
    }

    /// The user is a system admin, who may do anything.
    pub fn is_admin(&self) -> bool {
        self.own.iter().any(|role| role == "system_admin")
    }

    /// The user is a guest on the server.
    pub fn is_guest(&self) -> bool {
        self.own.iter().any(|role| role == "system_guest")
    }

    /// The user's roles that count in a team, and in a channel of it with
    /// their membership there.
    ///
    /// A channel membership's roles already name its scheme's roles, and
    /// a moderated channel's scheme has its own member role, so adding
    /// `channel_user` too would grant what moderation took away (posting
    /// in a read-only channel). Only a membership that names none falls
    /// back to the default roles.
    pub fn names(&self, team_id: &str, member: Option<&ChannelMember>) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut add = |name: &str| {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        };
        if let Some(member) = member {
            if member.roles.trim().is_empty() {
                add("channel_user");
                if member.scheme_admin {
                    add("channel_admin");
                }
            }
            member.roles.split_whitespace().for_each(&mut add);
        }
        if let Some(team) = self.teams.as_ref().and_then(|teams| teams.get(team_id)) {
            add(if team.scheme_guest {
                "team_guest"
            } else {
                "team_user"
            });
            if team.scheme_admin {
                add("team_admin");
            }
            team.roles.split_whitespace().for_each(&mut add);
        }
        self.own.iter().for_each(|name| add(name));
        names
    }

    /// Whether it is known what the roles `names` allow.
    pub fn are_known(&self, names: &[String]) -> bool {
        self.teams.is_some()
            && !names.is_empty()
            && names.iter().all(|name| self.permissions.contains_key(name))
    }

    /// Whether one of the roles `names` is known to grant `permission`.
    pub fn grants(&self, names: &[String], permission: &str) -> bool {
        self.is_admin()
            || names
                .iter()
                .filter_map(|name| self.permissions.get(name))
                .flatten()
                .any(|granted| granted == permission)
    }

    /// The same, but until all of the roles are known everything is allowed:
    /// the server has the last word either way.
    pub fn allow(&self, names: &[String], permission: &str) -> bool {
        !self.are_known(names) || self.grants(names, permission)
    }

    /// Whether the user has `permission` in a team, or it is not known yet.
    pub fn allow_in_team(&self, team_id: &str, permission: &str) -> bool {
        // A team joined since the roles were asked for is not among them:
        // the user's roles in it are not known, whatever is known elsewhere.
        let in_team = |teams: &HashMap<String, TeamMember>| teams.contains_key(team_id);
        if !self.teams.as_ref().is_some_and(in_team) {
            return true;
        }
        self.allow(&self.names(team_id, None), permission)
    }

    /// Whether the user is known to have `permission` in a team. For what few
    /// people may do, so that it doesn't show and then go.
    pub fn grant_in_team(&self, team_id: &str, permission: &str) -> bool {
        self.grants(&self.names(team_id, None), permission)
    }

    /// Of the roles `names`, and of the user's teams, what is not known and
    /// was not asked for. It counts as asked for from now on.
    pub fn ask(&mut self, names: Vec<String>) -> Unknown {
        let teams = !std::mem::replace(&mut self.asked_teams, true);
        let roles = names
            .into_iter()
            .filter(|name| !self.permissions.contains_key(name) && self.asked.insert(name.clone()))
            .collect();
        Unknown { teams, roles }
    }

    /// The user's roles in every team they are in.
    pub fn names_in_teams(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for team_id in self.teams.iter().flat_map(|teams| teams.keys()) {
            names.extend(self.names(team_id, None));
        }
        names.sort();
        names.dedup();
        names
    }

    /// A question did not get to the server, so [`Self::ask`] asks again.
    pub fn lost(&mut self) {
        self.asked.clear();
        self.asked_teams = self.teams.is_some();
    }

    /// Whether the server lets the user move threads out of a channel of this
    /// `kind` (`O`, `P`, `D` or `G`): their roles and email, and the settings
    /// for private channels and conversations.
    pub fn may_move_threads(&self, settings: &MoveThreads, kind: &str, email: &str) -> bool {
        let from = match kind {
            "O" => true,
            "P" => settings.from_private,
            "D" => settings.from_direct,
            _ => settings.from_group,
        };
        from && settings.permits(&self.own.join(" "), email)
    }
}

/// What the user may do to a public or private channel. Conversations allow
/// none of the changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelPermissions {
    /// Make people channel admins or not.
    pub roles: bool,
    /// Add and remove people.
    pub members: bool,
    /// Rename it and edit its header and purpose.
    pub edit: bool,
    /// Archive it.
    pub archive: bool,
    /// Set its banner, on a server that has them.
    pub banner: bool,
    /// Make a public channel private or a private one public.
    pub convert: bool,
    /// Unarchive it, for which the server asks the team's permission (#965).
    pub unarchive: bool,
    /// Leave it.
    pub leave: bool,
    /// Post in it. A moderated, read-only channel takes this from its
    /// members' role.
    pub post: bool,
    /// React to its messages.
    pub react: bool,
    /// Notify everyone with `@channel`, `@all` and `@here`.
    pub channel_mentions: bool,
    /// Notify a group with its name.
    pub group_mentions: bool,
}

impl ChannelPermissions {
    /// What `may` allows, which says whether the user has a permission, in
    /// the channel called `name` in addresses.
    pub fn of(public: bool, name: &str, may: impl Fn(&str) -> bool) -> Self {
        let either =
            |if_public: &str, if_private: &str| may(if public { if_public } else { if_private });
        let default = name == DEFAULT_CHANNEL;
        Self {
            roles: may("manage_channel_roles"),
            members: either(
                "manage_public_channel_members",
                "manage_private_channel_members",
            ),
            edit: either(
                "manage_public_channel_properties",
                "manage_private_channel_properties",
            ),
            archive: !default && either("delete_public_channel", "delete_private_channel"),
            banner: either(
                "manage_public_channel_banner",
                "manage_private_channel_banner",
            ),
            convert: !default
                && either(
                    "convert_public_channel_to_private",
                    "convert_private_channel_to_public",
                ),
            unarchive: may("manage_team"),
            leave: !default,
            post: may("create_post"),
            react: may("add_reaction"),
            channel_mentions: may("use_channel_mentions"),
            group_mentions: may("use_group_mentions"),
        }
    }
}

/// The permissions that let someone manage a team's integrations (#1071), as
/// the webapp's Integrations entry asks: any of them.
pub const INTEGRATIONS: [&str; 11] = [
    "manage_incoming_webhooks",
    "manage_own_incoming_webhooks",
    "manage_slash_commands",
    "manage_own_slash_commands",
    "manage_outgoing_webhooks",
    "manage_own_outgoing_webhooks",
    "create_bot",
    "manage_bots",
    "manage_others_bots",
    "manage_oauth",
    "manage_outgoing_oauth_connections",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn role(name: &str, permissions: &[&str]) -> Role {
        Role {
            name: name.into(),
            permissions: permissions.iter().map(|&p| p.to_owned()).collect(),
        }
    }

    fn in_team() -> Roles {
        let mut roles = Roles::default();
        roles.know_own("system_user");
        roles.know_teams(&[TeamMember {
            team_id: "t".into(),
            ..TeamMember::default()
        }]);
        roles
    }

    #[test]
    fn everything_is_allowed_until_the_roles_are_known() {
        let mut roles = in_team();
        assert!(roles.allow_in_team("t", "manage_team"));
        assert!(!roles.grant_in_team("t", "manage_team"));
        roles.know(&[
            role("system_user", &[]),
            role("team_user", &["join_public_channels"]),
        ]);
        assert!(!roles.allow_in_team("t", "manage_team"));
        assert!(roles.grant_in_team("t", "join_public_channels"));
        roles.know_own("system_admin system_user");
        assert!(roles.grant_in_team("t", "manage_team"));
    }

    #[test]
    fn a_team_joined_since_the_roles_were_asked_for_allows_everything() {
        let mut roles = in_team();
        roles.know(&[role("system_user", &[]), role("team_user", &[])]);
        assert!(!roles.allow_in_team("t", "create_public_channel"));
        assert!(roles.allow_in_team("joined later", "create_public_channel"));
        assert!(!roles.grant_in_team("joined later", "manage_team"));
    }

    #[test]
    fn a_moderated_channel_keeps_what_it_took_from_its_members() {
        let mut roles = in_team();
        roles.know(&[
            role("system_user", &[]),
            role("team_user", &[]),
            role("moderated", &["add_reaction"]),
            role("channel_admin", &["create_post"]),
        ]);
        let member = ChannelMember {
            roles: "moderated".into(),
            scheme_admin: true,
            ..ChannelMember::default()
        };
        let names = roles.names("t", Some(&member));
        let rights = ChannelPermissions::of(true, "releases", |p| roles.allow(&names, p));
        assert!(rights.react && !rights.post);
    }

    #[test]
    fn each_role_is_asked_for_once() {
        let mut roles = in_team();
        let names = roles.names("t", None);
        let asked = roles.ask(names.clone());
        assert!(asked.teams);
        assert_eq!(asked.roles, ["team_user", "system_user"]);
        assert_eq!(roles.ask(names.clone()), Unknown::default());
        roles.lost();
        assert_eq!(roles.ask(names).roles.len(), 2);
    }

    #[test]
    fn nobody_leaves_archives_or_converts_town_square() {
        let rights = ChannelPermissions::of(true, DEFAULT_CHANNEL, |_| true);
        assert!(rights.edit && !rights.leave && !rights.archive && !rights.convert);
    }
}
