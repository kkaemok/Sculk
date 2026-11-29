//! Optional bounded observations. No message bodies, names, or account IDs are retained.
use crate::{
    Event, MembershipKind, MessageId, MessageType, RegistrationError, RoomId, RoomMemberId,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use time::{OffsetDateTime, UtcOffset};

const RECENT: usize = 4096;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MemberActivity {
    pub messages: u64,
    pub images: u64,
    pub videos: u64,
    pub files: u64,
    pub commands: u64,
    pub joins: u64,
    pub leaves: u64,
    pub rejoins: u64,
    pub first_message_ms: Option<i64>,
    pub last_message_ms: Option<i64>,
    pub last_join_ms: Option<i64>,
    pub last_leave_ms: Option<i64>,
    pub messages_today: u64,
    pub messages_week: u64,
    pub messages_month: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RoomActivity {
    pub started_ms: i64,
    pub messages_today: u64,
    pub active_today: u64,
    pub saturated: bool,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Window {
    key: i64,
    count: u64,
}
impl Window {
    fn increment(&mut self, key: i64) {
        if self.key != key {
            self.key = key;
            self.count = 0;
        }
        self.count = self.count.saturating_add(1);
    }
    fn count(self, key: i64) -> u64 {
        if self.key == key {
            self.count
        } else {
            0
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Member {
    observations: MemberActivity,
    day: Window,
    week: Window,
    month: Window,
}

#[derive(Default)]
struct Room {
    messages: Window,
    members: HashMap<RoomMemberId, Member>,
    saturated: bool,
    started_ms: i64,
}

struct State {
    rooms: HashMap<RoomId, Room>,
    count: usize,
    recent: HashSet<(RoomId, MessageId)>,
    order: VecDeque<(RoomId, MessageId)>,
}

/// Versioned room snapshot for host-owned persistence. No message content.
#[derive(Serialize, Deserialize)]
pub struct ActivitySnapshot {
    version: u8,
    offset_minutes: i16,
    started_ms: i64,
    messages: Window,
    saturated: bool,
    members: Vec<(i64, Member)>,
    recent: Vec<i64>,
}

/// Host-owned, opt-in activity totals for authorized rooms. The SDK keeps
/// bounded memory; a host may persist and restore room snapshots.
pub struct Activity {
    state: Mutex<State>,
    capacity: usize,
    offset: UtcOffset,
}

impl Activity {
    pub fn new(
        rooms: &[RoomId],
        capacity: usize,
        offset_minutes: i16,
    ) -> Result<Self, RegistrationError> {
        if !(1..=16).contains(&rooms.len())
            || !(1..=4096).contains(&capacity)
            || !(-840..=840).contains(&offset_minutes)
        {
            return Err(RegistrationError::Limit);
        }
        let started_ms = wall_time().ok_or(RegistrationError::Invalid)?;
        let map: HashMap<_, _> = rooms
            .iter()
            .map(|room| {
                (
                    *room,
                    Room {
                        started_ms,
                        ..Room::default()
                    },
                )
            })
            .collect();
        if map.len() != rooms.len() {
            return Err(RegistrationError::Duplicate);
        }
        Ok(Self {
            state: Mutex::new(State {
                rooms: map,
                count: 0,
                recent: HashSet::new(),
                order: VecDeque::new(),
            }),
            capacity,
            offset: UtcOffset::from_whole_seconds(i32::from(offset_minutes) * 60)
                .map_err(|_| RegistrationError::Invalid)?,
        })
    }

    pub fn snapshot_room(&self, room: RoomId) -> Result<ActivitySnapshot, RegistrationError> {
        let state = self.state.lock().map_err(|_| RegistrationError::Invalid)?;
        let scoped = state.rooms.get(&room).ok_or(RegistrationError::Invalid)?;
        let mut members: Vec<_> = scoped
            .members
            .iter()
            .map(|(id, member)| {
                (
                    id.get(),
                    Member {
                        observations: member.observations,
                        day: member.day,
                        week: member.week,
                        month: member.month,
                    },
                )
            })
            .collect();
        members.sort_unstable_by_key(|(id, _)| *id);
        Ok(ActivitySnapshot {
            version: 1,
            offset_minutes: (self.offset.whole_seconds() / 60) as i16,
            started_ms: scoped.started_ms,
            messages: scoped.messages,
            saturated: scoped.saturated,
            members,
            recent: state
                .order
                .iter()
                .filter(|(candidate, _)| *candidate == room)
                .map(|(_, id)| id.get())
                .collect(),
        })
    }

    pub fn restore_room(
        &self,
        room: RoomId,
        snapshot: ActivitySnapshot,
    ) -> Result<(), RegistrationError> {
        if snapshot.version != 1
            || snapshot.members.len() > self.capacity
            || snapshot.recent.len() > RECENT
            || snapshot.started_ms < 0
        {
            return Err(RegistrationError::Invalid);
        }
        let same_offset = i32::from(snapshot.offset_minutes) * 60 == self.offset.whole_seconds();
        let mut members = HashMap::new();
        for (id, mut member) in snapshot.members {
            let id = RoomMemberId::new(id).map_err(|_| RegistrationError::Invalid)?;
            if !same_offset {
                member.day = Window::default();
                member.week = Window::default();
                member.month = Window::default();
            }
            if members.insert(id, member).is_some() {
                return Err(RegistrationError::Duplicate);
            }
        }
        let mut recent = Vec::new();
        let mut unique = HashSet::new();
        for id in snapshot.recent {
            let id = MessageId::new(id).map_err(|_| RegistrationError::Invalid)?;
            if !unique.insert(id) {
                return Err(RegistrationError::Duplicate);
            }
            recent.push((room, id));
        }
        let mut state = self.state.lock().map_err(|_| RegistrationError::Invalid)?;
        let old_count = state
            .rooms
            .get(&room)
            .ok_or(RegistrationError::Invalid)?
            .members
            .len();
        if state.count - old_count + members.len() > self.capacity {
            return Err(RegistrationError::Limit);
        }
        state.count = state.count - old_count + members.len();
        state.rooms.insert(
            room,
            Room {
                messages: if same_offset {
                    snapshot.messages
                } else {
                    Window::default()
                },
                members,
                saturated: snapshot.saturated,
                started_ms: snapshot.started_ms,
            },
        );
        state.recent.retain(|(candidate, _)| *candidate != room);
        state.order.retain(|(candidate, _)| *candidate != room);
        for key in recent {
            if state.order.len() == RECENT {
                let oldest = state.order.pop_front().expect("bounded window");
                state.recent.remove(&oldest);
            }
            state.recent.insert(key);
            state.order.push_back(key);
        }
        Ok(())
    }

    fn windows(&self, ms: i64) -> Option<(i64, i64, i64)> {
        let time = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
            .ok()?
            .checked_to_offset(self.offset)?;
        let day = (ms.div_euclid(1000) + i64::from(self.offset.whole_seconds())).div_euclid(86_400);
        Some((
            day,
            (day + 3).div_euclid(7),
            i64::from(time.year()) * 12 + i64::from(u8::from(time.month())),
        ))
    }

    /// Forget both aggregates and duplicate observations for this room.
    pub fn clear_room(&self, room: RoomId) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let Some(scoped) = state.rooms.get_mut(&room) else {
            return false;
        };
        let count = scoped.members.len();
        *scoped = Room {
            started_ms: wall_time().unwrap_or(scoped.started_ms),
            ..Room::default()
        };
        state.count -= count;
        state.recent.retain(|(candidate, _)| *candidate != room);
        state.order.retain(|(candidate, _)| *candidate != room);
        true
    }

    pub fn member(&self, room: RoomId, id: RoomMemberId) -> Option<MemberActivity> {
        let state = self.state.lock().ok()?;
        let member = state.rooms.get(&room)?.members.get(&id)?;
        let (day, week, month) = self.windows(wall_time()?)?;
        Some(MemberActivity {
            messages_today: member.day.count(day),
            messages_week: member.week.count(week),
            messages_month: member.month.count(month),
            ..member.observations
        })
    }

    pub fn room(&self, room: RoomId) -> Option<RoomActivity> {
        let state = self.state.lock().ok()?;
        let observed = state.rooms.get(&room)?;
        let (day, _, _) = self.windows(wall_time()?)?;
        Some(RoomActivity {
            started_ms: observed.started_ms,
            messages_today: observed.messages.count(day),
            active_today: observed
                .members
                .values()
                .filter(|member| member.day.count(day) != 0)
                .count() as u64,
            saturated: observed.saturated,
        })
    }

    /// Competition rank among retained members. Saturation makes rankings unavailable.
    pub fn rank(&self, room: RoomId, id: RoomMemberId) -> Option<u64> {
        let state = self.state.lock().ok()?;
        let room = state.rooms.get(&room)?;
        if room.saturated {
            return None;
        }
        let count = room.members.get(&id)?.observations.messages;
        Some(
            1 + room
                .members
                .values()
                .filter(|candidate| candidate.observations.messages > count)
                .count() as u64,
        )
    }

    pub(crate) fn observe(&self, event: &Event) -> bool {
        let Some(ms) = wall_time() else {
            return false;
        };
        self.observe_at(event, ms)
    }

    fn observe_at(&self, event: &Event, ms: i64) -> bool {
        let (room_id, profile_id) = match event {
            Event::Message(message) => {
                let Some(member) = message.room_member() else {
                    return false;
                };
                (message.room, member)
            }
            Event::Member(observed) => (observed.change.room, observed.change.member),
            _ => return false,
        };
        let Some((day, week, month)) = self.windows(ms) else {
            return false;
        };
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if !state.rooms.contains_key(&room_id) {
            return false;
        }
        if let Event::Message(message) = event {
            let key = (room_id, message.id);
            if !state.recent.insert(key) {
                return false;
            }
            if state.order.len() == RECENT {
                let oldest = state.order.pop_front().expect("full bounded event window");
                state.recent.remove(&oldest);
            }
            state.order.push_back(key);
        }
        let State { rooms, count, .. } = &mut *state;
        let room = rooms.get_mut(&room_id).expect("admitted statistics room");
        if matches!(event, Event::Message(_)) {
            room.messages.increment(day);
        }
        if !room.members.contains_key(&profile_id) {
            if *count == self.capacity {
                room.saturated = true;
                return false;
            }
            *count += 1;
        }
        let member = room.members.entry(profile_id).or_default();
        let totals = &mut member.observations;
        match event {
            Event::Message(message) => {
                totals.messages = totals.messages.saturating_add(1);
                totals.first_message_ms.get_or_insert(ms);
                totals.last_message_ms = Some(ms);
                member.day.increment(day);
                member.week.increment(week);
                member.month.increment(month);
                let typed = match message.kind {
                    MessageType::Photo | MessageType::MultiPhoto => Some(&mut totals.images),
                    MessageType::Video => Some(&mut totals.videos),
                    MessageType::File => Some(&mut totals.files),
                    _ => None,
                };
                if let Some(count) = typed {
                    *count = count.saturating_add(1);
                }
            }
            Event::Member(observed) if observed.change.kind == MembershipKind::Added => {
                totals.joins = totals.joins.saturating_add(1);
                totals.last_join_ms = Some(ms);
                if observed.rejoined {
                    totals.rejoins = totals.rejoins.saturating_add(1);
                }
            }
            Event::Member(_) => {
                totals.leaves = totals.leaves.saturating_add(1);
                totals.last_leave_ms = Some(ms);
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn command(&self, room: RoomId, id: RoomMemberId) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(member) = state
                .rooms
                .get_mut(&room)
                .and_then(|room| room.members.get_mut(&id))
            {
                member.observations.commands = member.observations.commands.saturating_add(1);
            }
        }
    }
}

fn wall_time() -> Option<i64> {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis(),
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;
    use sculk_protocol::{Command, Packet};

    fn message(room: RoomId, member: RoomMemberId, log: i64) -> Event {
        Event::Message(
            Message::from_packet(
                Packet::from_document(
                    0,
                    Command::new("MSG").unwrap(),
                    &bson::doc! {
                        "chatId": room.get(),
                        "chatLog": {"logId": log, "authorId": member.get(),
                            "type": 1, "sendAt": 0, "message": "합성"},
                    },
                )
                .unwrap(),
            )
            .unwrap(),
        )
    }

    #[test]
    fn aggregates_are_scoped_deduplicated_bounded_and_clearable() {
        let first = RoomId::new(1).unwrap();
        let second = RoomId::new(2).unwrap();
        let other = RoomId::new(3).unwrap();
        let member = RoomMemberId::new(i64::MAX).unwrap();
        let activity = Activity::new(&[first, second], 2, 540).unwrap();
        assert!(activity.observe(&message(first, member, 1)));
        assert!(!activity.observe(&message(first, member, 1)));
        assert!(activity.observe(&message(second, member, 1)));
        assert!(!activity.observe(&message(other, member, 1)));
        assert_eq!(activity.member(first, member).unwrap().messages, 1);
        assert_eq!(activity.member(second, member).unwrap().messages_today, 1);
        assert_eq!(activity.rank(first, member), Some(1));
        assert!(!activity.observe(&message(first, RoomMemberId::new(2).unwrap(), 2)));
        assert!(activity.room(first).unwrap().saturated);
        assert_eq!(activity.rank(first, member), None);
        assert!(activity.clear_room(first));
        assert!(activity.member(first, member).is_none());
        assert_eq!(activity.member(second, member).unwrap().messages, 1);
    }

    #[test]
    fn seoul_windows_roll_over_at_local_midnight_and_monday() {
        let activity = Activity::new(&[RoomId::new(1).unwrap()], 1, 540).unwrap();
        let before = time::Date::from_calendar_date(2024, time::Month::June, 30)
            .unwrap()
            .with_hms(14, 59, 59)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
            * 1000;
        let earlier = activity.windows(before).unwrap();
        let later = activity.windows(before + 1000).unwrap();
        assert_eq!(later, (earlier.0 + 1, earlier.1 + 1, earlier.2 + 1));
    }
}
