//! The user's teams: joining and leaving them, who is in them, and inviting
//! people.

use std::collections::HashSet;

use matty_api::InviteOutcome;
use matty_api::capabilities::ServerCapabilities;
use matty_api::models::{Team, User};
use matty_model::invites::{self, InviteLink, email_list};
use matty_model::sidebar::TeamWithUnreads;
use matty_model::teams::{normalize_domains, team_handle};
use matty_sync::{Command, Picture, Request};

use super::{Session, State, lock};
use crate::api::rows::{ChannelRow, CoreEvent, TeamRights};
use crate::api::teams::{JoinableTeam, TeamAbout};

/// What the server says about its teams.
#[derive(Default)]
pub(super) struct TeamRules {
    /// The one team everybody is in, by its name in addresses. Nobody joins or
    /// leaves a team on a server that has one.
    primary: Option<String>,
    /// The server said what it allows.
    known: bool,
    /// People can be invited by email, and as guests.
    emails: bool,
    guests: bool,
    /// The address the admin set, which the server's own links start with.
    pub(super) site_url: Option<String>,
    /// The teams, by id, whose people come from a directory.
    synced: HashSet<String>,
}

impl TeamRules {
    pub(super) fn know_server(&mut self, server: &ServerCapabilities) {
        self.known = true;
        self.primary.clone_from(&server.primary_team);
        self.emails = server.gates.email_invites;
        self.guests = server.gates.guest_invites;
        self.site_url.clone_from(&server.site_url);
    }

    pub(super) fn know_teams(&mut self, teams: &[TeamWithUnreads]) {
        let synced = teams.iter().filter(|team| team.group_constrained);
        self.synced = synced.map(|team| team.id.clone()).collect();
    }
}

impl Session {
    pub fn join_by_link(&self, link: &str) -> Option<String> {
        let link = {
            let state = lock(&self.state);
            invites::invite_link(link, &state.server, state.team_rules.site_url.as_deref())
        };
        match link {
            InviteLink::Invite(invite_id) => {
                self.send(Request::JoinTeamByInvite { invite_id });
                None
            }
            InviteLink::OtherServer(host) => Some(format!(
                "That link is for {host}. Switch to that server, or add it, to join."
            )),
            InviteLink::Invalid => {
                Some("That isn't an invite link. Invite links end in ?id= and a code.".to_owned())
            }
        }
    }

    pub fn create_team(&self, name: &str) {
        let mut handle = team_handle(name);
        if handle.len() < 2 {
            // Nothing of a name such as "日本" can be in an address.
            handle = format!("team-{}", jiff::Timestamp::now().as_millisecond());
        }
        self.send(Request::CreateTeam {
            display_name: name.trim().to_owned(),
            name: handle,
        });
    }

    pub fn change_team(&self, team_id: String, name: &str, about: &str, domains: &str) {
        self.send(Request::PatchTeam {
            team_id,
            patch: matty_api::TeamPatch {
                display_name: Some(name.trim().to_owned()),
                description: Some(about.trim().to_owned()),
                allow_open_invite: None,
                allowed_domains: Some(normalize_domains(domains)),
            },
        });
    }

    pub fn load_team_people(&self, team_id: String) {
        let mut state = lock(&self.state);
        if state.demo {
            state.demo_members = Some(team_id.clone());
            self.send(Command::FindPeople { team_id });
        } else {
            self.send(Request::TeamPeople { team_id });
        }
    }

    pub fn find_invitable(&self, team_id: String) {
        let group_constrained = lock(&self.state).team_rules.synced.contains(&team_id);
        self.send(Request::TeamNonMembers {
            team_id,
            group_constrained,
        });
    }

    /// Invites people as members, or as guests of `guest_channels` when there
    /// are any.
    pub fn invite_by_email(
        &self,
        team_id: String,
        addresses: &str,
        guest_channels: Vec<String>,
        message: &str,
    ) {
        self.send(Request::InviteByEmail {
            team_id,
            emails: email_list(addresses),
            guest_channels,
            message: message.trim().to_owned(),
        });
    }

    /// The channels of a team that a guest can be let into: the user's own, by
    /// name.
    pub fn guest_channels(&self, team_id: &str) -> Vec<ChannelRow> {
        let mut state = lock(&self.state);
        let sections = state.sidebars.get(team_id).cloned().unwrap_or_default();
        let channels = sections.iter().flat_map(|section| &section.channels);
        let mut rows: Vec<ChannelRow> = channels
            .filter(|channel| matches!(channel.kind.as_str(), "O" | "P"))
            .map(|channel| state.channel_row(channel))
            .collect();
        rows.sort_by_key(|row| (row.name.to_lowercase(), row.id.clone()));
        rows.dedup_by(|a, b| a.id == b.id);
        rows
    }

    /// Marks everything in the open team read: its channels, the direct
    /// messages, and the threads the user follows.
    pub fn mark_team_read(&self) {
        let (team_id, unread) = {
            let state = lock(&self.state);
            let listed = state.listed_sections();
            let channels = listed.iter().flat_map(|section| &section.channels);
            let unread: Vec<String> = channels
                .filter(|channel| channel.unreads.is_unread())
                .map(|channel| channel.id.clone())
                .collect();
            (state.team.clone(), unread)
        };
        self.mark_read(&unread);
        self.send(Command::ReadAllThreads { team_id });
    }
}

impl State {
    pub(super) fn team_rights(&self) -> TeamRights {
        let allow = |permission: &str| self.roles.allow_in_team(&self.team, permission);
        // What few people may do shows once it is known that they may, so that
        // it does not come and go.
        let surely = |permission: &str| self.roles.grant_in_team(&self.team, permission);
        let rules = &self.team_rules;
        let is_primary = rules
            .primary
            .as_ref()
            .is_some_and(|primary| self.team_names.get(&self.team) == Some(primary));
        TeamRights {
            browse: allow("join_public_channels"),
            create_public: allow("create_public_channel"),
            create_private: allow("create_private_channel"),
            invite: !self.demo && surely("add_user_to_team"),
            manage: surely("manage_team"),
            join_teams: !self.demo && rules.known && rules.primary.is_none(),
            create_teams: !self.demo
                && rules.known
                && rules.primary.is_none()
                && surely("create_team"),
            leave: !self.demo && rules.known && !is_primary,
            create_groups: self.groups.can_create,
            integrate: self.may_integrate(),
        }
    }

    /// What to show once it is known who can be invited. The server leaves
    /// `invite_id` out for someone who may not invite, and turns links away
    /// for a team that follows a directory.
    pub(super) fn invitable(
        &mut self,
        team_id: String,
        invite_id: &str,
        users: &[User],
    ) -> CoreEvent {
        let open = !self.team_rules.synced.contains(&team_id);
        CoreEvent::Invitable {
            link: (open && !invite_id.is_empty())
                .then(|| invites::link_for(&self.server, invite_id)),
            by_email: open && self.team_rules.emails,
            guests: open && self.team_rules.emails && self.team_rules.guests,
            rows: self.people(users, false),
            team_id,
        }
    }

    /// Asks for the icons that are new, and says which teams have none anymore.
    pub(super) fn know_icons(&mut self, teams: &[TeamWithUnreads]) -> Vec<CoreEvent> {
        let mut gone = Vec::new();
        for team in teams {
            let team_id = team.id.clone();
            if team.icon == 0 {
                if self.team_icons.remove(&team_id).is_some() {
                    let bytes = Vec::new();
                    gone.push(CoreEvent::TeamIcon { team_id, bytes });
                }
            } else if self.team_icons.insert(team_id.clone(), team.icon) != Some(team.icon) {
                self.sync.send(Command::LoadPicture {
                    picture: Picture::TeamIcon,
                    id: team_id,
                    version: Some(team.icon),
                });
            }
        }
        gone
    }

    pub(super) fn team_about(&self, team: &Team) -> TeamAbout {
        let link = !team.group_constrained && !team.invite_id.is_empty();
        TeamAbout {
            id: team.id.clone(),
            name: team.display_name.clone(),
            about: team.description.clone(),
            open: team.allow_open_invite,
            domains: normalize_domains(&team.allowed_domains),
            link: link.then(|| invites::link_for(&self.server, &team.invite_id)),
            synced: team.group_constrained,
        }
    }

    pub(super) fn invited(&self, outcomes: &[InviteOutcome]) -> CoreEvent {
        let mut refused = Vec::new();
        for outcome in outcomes {
            let Some(error) = &outcome.error else {
                continue;
            };
            let who = match self.users.get(&outcome.user_id) {
                _ if !outcome.email.is_empty() => outcome.email.clone(),
                Some(user) => self.names.of(user),
                None => "Someone".to_owned(),
            };
            let why = match error.message.as_str() {
                "" => &error.id,
                message => message,
            };
            refused.push(format!("{who}: {why}"));
        }
        CoreEvent::Invited {
            sent: (outcomes.len() - refused.len()) as u32,
            refused,
        }
    }
}

/// The teams the user can join, as the engine sorted them: by name.
pub(super) fn joinable(teams: &[Team]) -> Vec<JoinableTeam> {
    teams
        .iter()
        .map(|team| JoinableTeam {
            id: team.id.clone(),
            name: team.display_name.clone(),
            about: team.description.clone(),
        })
        .collect()
}
