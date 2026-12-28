//! The sections of Home, which the server keeps for all of the user's devices.

use std::collections::HashSet;

use matty_model::sections::{CategoryKind, MAX_NAME, Sorting, dm_limit, shown_conversations};
use matty_model::sidebar::{SidebarChannel, SidebarSection};
use matty_sync::Command;

use super::{Session, State, lock};
use crate::api::rows::ChannelSection;
use crate::api::sections::{ChannelPlace, SectionName, SectionSort};

impl Session {
    pub fn create_section(&self, name: &str, channel_id: Option<String>) {
        let team_id = lock(&self.state).team.clone();
        self.send(Command::CreateCategory {
            team_id,
            name: name.trim().to_owned(),
            channel_id,
        });
    }

    /// Moves a section past the one drawn before or after it. Those that Home
    /// does not draw, as they are empty, do not count.
    pub fn move_section(&self, section_id: String, up: bool) {
        let index = lock(&self.state).place_beside(&section_id, up);
        if let Some(index) = index {
            self.send(Command::PlaceCategory {
                category_id: section_id,
                index,
            });
        }
    }

    pub fn channel_place(&self, channel_id: &str) -> ChannelPlace {
        lock(&self.state).channel_place(channel_id)
    }

    /// Marks those of `channel_ids` read that are not.
    pub fn mark_read(&self, channel_ids: &[String]) {
        let unread: Vec<String> = lock(&self.state)
            .channels()
            .filter(|channel| channel_ids.contains(&channel.id) && channel.unreads.is_unread())
            .map(|channel| channel.id.clone())
            .collect();
        for channel_id in unread {
            self.send(Command::ViewChannel {
                channel_id,
                prev_channel_id: String::new(),
            });
        }
    }
}

/// How many direct messages Home lists when the user has not chosen, as in
/// Mattermost's phone app.
const DM_LIMIT: usize = 20;

/// Whether Home draws a section. One the user just made is empty, and has to
/// be there to be filled.
fn is_drawn(section: &SidebarSection) -> bool {
    section.kind == "custom" || !section.channels.is_empty()
}

/// Whether a channel is in the section of unread ones at the top, when the
/// user has that.
fn is_gathered(channel: &SidebarChannel, gathers: bool) -> bool {
    let unread = channel.unreads.messages > 0 && !channel.muted;
    gathers && (unread || channel.unreads.mentions > 0)
}

/// Where a section goes to be past the one Home shows before or after it. One
/// whose channels are all in the section of unread ones does not show.
fn place_beside(
    sections: &[SidebarSection],
    section_id: &str,
    up: bool,
    gathers: bool,
) -> Option<usize> {
    let shows = |section: &SidebarSection| {
        let mut channels = section.channels.iter();
        is_drawn(section)
            && (section.kind == "custom" || channels.any(|one| !is_gathered(one, gathers)))
    };
    let at = sections.iter().position(|s| s.id == section_id)?;
    if up {
        sections[..at].iter().rposition(shows)
    } else {
        Some(at + 1 + sections[at + 1..].iter().position(shows)?)
    }
}

impl State {
    /// The open team's sections, those with direct messages too, which can be
    /// listed under the team or under none.
    pub(super) fn listed_sections(&self) -> Vec<SidebarSection> {
        let mut seen = HashSet::new();
        [self.team.as_str(), ""]
            .iter()
            .filter_map(|team| self.sidebars.get(*team))
            .flat_map(|sections| sections.iter())
            .filter(|section| seen.insert(section.id.clone()))
            .cloned()
            .collect()
    }

    /// How many direct messages Home lists. Messages has them all.
    fn dm_limit(&self) -> usize {
        let chosen = self.display.account.as_deref().and_then(dm_limit);
        chosen.unwrap_or(DM_LIMIT)
    }

    /// The sections Home draws, each in its own order.
    pub(super) fn drawn_sections(&mut self, listed: &[SidebarSection]) -> Vec<ChannelSection> {
        let mut drawn = Vec::new();
        for section in listed.iter().filter(|section| is_drawn(section)) {
            let sorting = Sorting::of(section);
            let listed: Vec<_> = section.channels.iter().collect();
            let shown = if section.kind == "direct_messages" {
                shown_conversations(&listed, self.dm_limit(), None, |channel| {
                    channel
                        .dm_user
                        .as_ref()
                        .is_some_and(|user| user.delete_at != 0)
                })
            } else {
                vec![true; listed.len()]
            };
            let mut channels: Vec<_> = listed
                .into_iter()
                .zip(shown)
                .filter_map(|(channel, shown)| shown.then_some(channel))
                .map(|channel| (channel.active_at, self.channel_row(channel)))
                .collect();
            sorting.arrange(
                &mut channels,
                |(active_at, _)| *active_at,
                |(_, row)| row.name.clone(),
            );
            drawn.push(ChannelSection {
                id: section.id.clone(),
                title: section.display_name.clone(),
                channels: channels.into_iter().map(|(_, row)| row).collect(),
                custom: section.kind == "custom",
                sort: match sorting {
                    Sorting::Alphabetical => SectionSort::Alphabetical,
                    Sorting::Recent => SectionSort::Recent,
                    Sorting::Manual => SectionSort::ByHand,
                },
                muted: section.muted,
                collapsed: section.collapsed,
                kept: true,
            });
        }
        drawn
    }

    fn place_beside(&self, section_id: &str, up: bool) -> Option<usize> {
        let sections = self.sidebars.get(&self.team)?;
        place_beside(sections, section_id, up, self.me.display.group_unreads)
    }

    fn channel_place(&self, channel_id: &str) -> ChannelPlace {
        let listed = self.listed_sections();
        let holds = |section: &&SidebarSection| section.channels.iter().any(|c| c.id == channel_id);
        let section = listed.iter().find(holds);
        let direct = self
            .channel(channel_id)
            .is_some_and(|channel| matches!(channel.kind.as_str(), "D" | "G"));
        let gathered = self
            .channel(channel_id)
            .is_some_and(|channel| is_gathered(channel, self.me.display.group_unreads));
        // Only a section in the user's own order has a next and a last place,
        // and the one of unread channels has its own order.
        let by_hand = section
            .filter(|section| Sorting::of(section) == Sorting::Manual && !gathered)
            .map(|section| &section.channels);
        ChannelPlace {
            section_id: section.map(|s| s.id.clone()).unwrap_or_default(),
            can_move_up: by_hand
                .and_then(|channels| channels.first())
                .is_some_and(|first| first.id != channel_id),
            can_move_down: by_hand
                .and_then(|channels| channels.last())
                .is_some_and(|last| last.id != channel_id),
            others: listed
                .iter()
                .filter(|section| {
                    CategoryKind::from_server(&section.kind).takes(direct) && !holds(section)
                })
                .map(|section| SectionName {
                    id: section.id.clone(),
                    title: section.display_name.clone(),
                })
                .collect(),
        }
    }
}

/// The most characters in a section's name.
pub fn longest_name() -> u32 {
    MAX_NAME as u32
}
