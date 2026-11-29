use crate::{OpenLinkId, RegistrationError, RoomId, RoomMemberId};
use sculk_client::{
    members::Cache,
    read_only::{MemberSnapshot, RoomDetails},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Availability of a room-scoped observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotStatus {
    Unavailable,
    Partial,
    Stale,
    Complete,
}

#[derive(Clone, Debug)]
pub struct RoomInformation {
    pub room: RoomId,
    pub name: Option<Arc<str>>,
    pub active_members: Option<u32>,
    pub open_link: Option<OpenLinkId>,
    pub unread: Option<u32>,
}

impl From<RoomDetails> for RoomInformation {
    fn from(details: RoomDetails) -> Self {
        Self {
            room: details.info.id,
            name: details.name.map(Arc::from),
            active_members: details.info.active_members,
            open_link: details.link,
            unread: details.unread,
        }
    }
}

/// One cached scoped display name. IDs are never global identities.
#[derive(Clone)]
pub struct MemberInformation {
    pub room: RoomId,
    pub id: RoomMemberId,
    pub name: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, thiserror::Error)]
pub enum DirectoryError {
    #[error("room metadata is unauthorized or unavailable")]
    Unavailable,
    #[error("more than one member has that display name")]
    Ambiguous,
    #[error("room directory limit or integrity check failed")]
    Limit,
}

struct Room {
    information: Option<(RoomInformation, Instant)>,
    snapshot: Option<(SnapshotStatus, Instant)>,
}
struct State {
    cache: Cache,
    rooms: HashMap<RoomId, Room>,
}

/// Caller-supplied read-only observations for a fixed list of authorized rooms.
/// Reads never fetch from the network or enter a room.
pub struct Directory {
    ttl: Duration,
    state: Mutex<State>,
}

impl Directory {
    pub fn new(
        rooms: &[RoomId],
        capacity: usize,
        ttl: Duration,
    ) -> Result<Self, RegistrationError> {
        if !(1..=16).contains(&rooms.len()) {
            return Err(RegistrationError::Limit);
        }
        let mapping: HashMap<_, _> = rooms
            .iter()
            .map(|room| {
                (
                    *room,
                    Room {
                        information: None,
                        snapshot: None,
                    },
                )
            })
            .collect();
        if mapping.len() != rooms.len() {
            return Err(RegistrationError::Duplicate);
        }
        let cache = Cache::new(capacity, ttl).map_err(|_| RegistrationError::Invalid)?;
        Ok(Self {
            ttl,
            state: Mutex::new(State {
                cache,
                rooms: mapping,
            }),
        })
    }

    pub fn update_room(&self, info: RoomInformation, now: Instant) -> Result<(), DirectoryError> {
        if info.name.as_ref().is_some_and(|name| name.len() > 4096) {
            return Err(DirectoryError::Limit);
        }
        let expires = now.checked_add(self.ttl).ok_or(DirectoryError::Limit)?;
        let id = info.room;
        let mut state = self.state.lock().map_err(|_| DirectoryError::Unavailable)?;
        state
            .rooms
            .get_mut(&id)
            .ok_or(DirectoryError::Unavailable)?
            .information = Some((info, expires));
        Ok(())
    }

    pub fn update_members(
        &self,
        snapshot: MemberSnapshot,
        now: Instant,
    ) -> Result<(), DirectoryError> {
        let (room, status) = match &snapshot {
            MemberSnapshot::Complete(members) => (members.room, SnapshotStatus::Complete),
            MemberSnapshot::Partial { members, .. } => (members.room, SnapshotStatus::Partial),
        };
        let expires = now.checked_add(self.ttl).ok_or(DirectoryError::Limit)?;
        let mut state = self.state.lock().map_err(|_| DirectoryError::Unavailable)?;
        if !state.rooms.contains_key(&room) {
            return Err(DirectoryError::Unavailable);
        }
        if status == SnapshotStatus::Partial {
            state.cache.invalidate(room);
        } else {
            state
                .cache
                .replace(snapshot, now)
                .map_err(|_| DirectoryError::Limit)?;
        }
        state
            .rooms
            .get_mut(&room)
            .ok_or(DirectoryError::Unavailable)?
            .snapshot = Some((status, expires));
        Ok(())
    }

    pub fn invalidate_members(&self, room: RoomId) {
        if let Ok(mut state) = self.state.lock() {
            state.cache.invalidate(room);
            if let Some(room) = state.rooms.get_mut(&room) {
                room.snapshot = None;
            }
        }
    }

    pub fn invalidate(&self, room: RoomId) {
        if let Ok(mut state) = self.state.lock() {
            state.cache.invalidate(room);
            if let Some(room) = state.rooms.get_mut(&room) {
                room.information = None;
                room.snapshot = None;
            }
        }
    }

    pub fn room(&self, room: RoomId, now: Instant) -> Option<RoomInformation> {
        let state = self.state.lock().ok()?;
        let (info, expires) = state.rooms.get(&room)?.information.as_ref()?;
        (*expires > now).then(|| info.clone())
    }

    pub fn status(&self, room: RoomId, now: Instant) -> SnapshotStatus {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.rooms.get(&room)?.snapshot)
            .map_or(SnapshotStatus::Unavailable, |(status, expires)| {
                if expires > now {
                    status
                } else {
                    SnapshotStatus::Stale
                }
            })
    }

    pub fn member(
        &self,
        room: RoomId,
        id: RoomMemberId,
        now: Instant,
    ) -> Option<MemberInformation> {
        let state = self.state.lock().ok()?;
        let member = state.cache.get(room, id, now)?;
        Some(MemberInformation {
            room,
            id,
            name: member.nickname.as_deref().map(Arc::from),
        })
    }

    pub fn named(
        &self,
        room: RoomId,
        name: &str,
        now: Instant,
    ) -> Result<Option<MemberInformation>, DirectoryError> {
        if name.len() > 1024 {
            return Err(DirectoryError::Limit);
        }
        let state = self.state.lock().map_err(|_| DirectoryError::Unavailable)?;
        if !state.rooms.contains_key(&room) {
            return Err(DirectoryError::Unavailable);
        }
        let Some(id) = state
            .cache
            .resolve_name(room, name, now)
            .map_err(|_| DirectoryError::Ambiguous)?
        else {
            return Ok(None);
        };
        Ok(Some(MemberInformation {
            room,
            id,
            name: Some(name.into()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Member, Members};

    #[test]
    fn complete_name_lookup_rejects_duplicates_and_stale_room_data() {
        let a = RoomId::new(1).unwrap();
        let b = RoomId::new(2).unwrap();
        let id = RoomMemberId::new(i64::MAX).unwrap();
        let ttl = Duration::from_secs(2);
        let now = Instant::now();
        let directory = Directory::new(&[a, b], 8, ttl).unwrap();
        let snapshot = |room, duplicate| {
            let mut members = vec![Member {
                user_id: id.get(),
                nickname: Some("같은 이름 😀".into()),
            }];
            if duplicate {
                members.push(Member {
                    user_id: 2,
                    nickname: Some("같은 이름 😀".into()),
                });
            }
            MemberSnapshot::Complete(Members {
                room,
                token: 0,
                members,
            })
        };
        directory.update_members(snapshot(a, true), now).unwrap();
        directory.update_members(snapshot(b, false), now).unwrap();
        assert!(matches!(
            directory.named(a, "같은 이름 😀", now),
            Err(DirectoryError::Ambiguous)
        ));
        assert_eq!(
            directory.named(b, "같은 이름 😀", now).unwrap().unwrap().id,
            id
        );
        assert!(directory.member(b, id, now + ttl).is_none());
        assert_eq!(directory.status(b, now + ttl), SnapshotStatus::Stale);
        directory.invalidate_members(a);
        assert!(directory.member(a, id, now).is_none());
        assert_eq!(directory.status(a, now), SnapshotStatus::Unavailable);
    }
}
