//! Explicit offline-only application events for trying scripts without an account.
use crate::Result;
use sculk_bot::{
    BotJoin, Directory, Event, Member, MemberObservation, MemberSnapshot, Members,
    MembershipChange, MembershipKind, RoomId, RoomMemberId,
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

struct Entry {
    present: bool,
    name: Option<Arc<str>>,
}

pub(super) struct Fixtures {
    pub directory: Option<Arc<Directory>>,
    members: HashMap<(RoomId, RoomMemberId), Entry>,
}

impl Fixtures {
    pub fn new(rooms: &[RoomId]) -> Result<Self> {
        Ok(Self {
            directory: if rooms.len() <= 16 {
                Some(Arc::new(Directory::new(
                    rooms,
                    1024,
                    Duration::from_secs(3600),
                )?))
            } else {
                None
            },
            members: HashMap::new(),
        })
    }

    pub fn parse(&mut self, line: &str, room: RoomId, bot: i64) -> Result<Option<Event>> {
        if line == ":ready" {
            return Ok(Some(Event::Ready(room)));
        }
        let Some((command, rest)) = line.split_once(' ') else {
            return Ok(None);
        };
        if !matches!(command, ":member-add" | ":member-leave" | ":bot-join") {
            return Ok(None);
        }
        let mut fields = rest.trim_start().splitn(2, char::is_whitespace);
        let member =
            RoomMemberId::new(fields.next().ok_or("fixture member ID required")?.parse()?)?;
        let name: Option<Arc<str>> = fields
            .next()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(Into::into);
        if name.as_ref().is_some_and(|name| name.len() > 1024) {
            return Err("fixture nickname exceeded size limit".into());
        }
        if command == ":bot-join" && member.get() != bot {
            return Err("fixture bot join requires the configured synthetic bot member ID".into());
        }
        let adding = command != ":member-leave";
        let key = (room, member);
        if self.members.len() == 1024 && !self.members.contains_key(&key) {
            return Err("offline member fixture limit exceeded".into());
        }
        let existing = self.members.get_mut(&key);
        let rejoined = match existing {
            Some(entry) if entry.present != adding => {
                entry.present = adding;
                if name.is_some() {
                    entry.name = name.clone();
                }
                adding
            }
            None if adding => {
                self.members.insert(
                    key,
                    Entry {
                        present: true,
                        name: name.clone(),
                    },
                );
                false
            }
            _ => return Err("fixture does not change the observed membership".into()),
        };
        let name = self.members.get(&key).and_then(|entry| entry.name.clone());
        if let Some(directory) = &self.directory {
            let members = self
                .members
                .iter()
                .filter(|((scope, _), entry)| *scope == room && entry.present)
                .map(|((_, id), entry)| Member {
                    user_id: id.get(),
                    nickname: entry.name.as_deref().map(str::to_owned),
                })
                .collect();
            directory.update_members(
                MemberSnapshot::Complete(Members {
                    room,
                    token: 0,
                    members,
                }),
                Instant::now(),
            )?;
        }
        let observation = MemberObservation {
            change: MembershipChange {
                room,
                member,
                kind: if adding {
                    MembershipKind::Added
                } else {
                    MembershipKind::Departed
                },
            },
            display_name: name,
            rejoined,
        };
        if command == ":bot-join" {
            return Ok(BotJoin::from_membership(observation, room, member).map(Event::BotJoin));
        }
        Ok(Some(Event::Member(observation)))
    }
}
