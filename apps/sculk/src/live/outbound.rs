use super::state::Admission;
use sculk_bot::{
    BoxFuture, Moderation, Outbound, OutboundError, OutboundReceipt, OutgoingMessage, RoomId,
    RoomMemberId, SessionOutbound,
};
use sculk_client::messaging::MessageReference;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Pending,
    Acknowledged(MessageReference),
    ModerationAcknowledged,
    Rejected(i64),
    NotSubmitted(&'static str),
    Unknown(&'static str),
    StorageFailed,
}

/// Bounded sequential admission for the active event. A dropped submitted
/// future leaves its last outcome pending so recovery never replays it.
pub(super) struct EventWrites {
    adapter: Arc<SessionOutbound>,
    interval: Duration,
    admission: Admission,
    outcomes: Mutex<Vec<Outcome>>,
}

impl EventWrites {
    pub fn new(adapter: Arc<SessionOutbound>, interval: Duration, admission: Admission) -> Self {
        Self {
            adapter,
            interval,
            admission,
            outcomes: Mutex::new(Vec::new()),
        }
    }

    pub fn outcomes(&self) -> Vec<Outcome> {
        self.outcomes
            .lock()
            .map(|outcomes| outcomes.clone())
            .unwrap_or_else(|_| vec![Outcome::Unknown("outcome-state-unavailable")])
    }

    async fn attempt(
        &self,
        request: BoxFuture<'_, Result<OutboundReceipt, OutboundError>>,
    ) -> Result<OutboundReceipt, OutboundError> {
        let index = {
            let mut outcomes = self.outcomes.lock().map_err(|_| OutboundError::NotSent)?;
            if outcomes.len() >= self.admission.limit()
                || outcomes.last().is_some_and(|value| {
                    !matches!(
                        value,
                        Outcome::Acknowledged(_) | Outcome::ModerationAcknowledged
                    )
                })
            {
                return Err(OutboundError::NotSent);
            }
            let index = outcomes.len();
            // The reservation prevents concurrent writes. It is still local.
            outcomes.push(Outcome::NotSubmitted("local-reservation"));
            index
        };
        if index != 0 {
            tokio::time::sleep(self.interval).await;
        }
        if self.admission.record(index).await.is_err() {
            self.outcomes.lock().map_err(|_| OutboundError::NotSent)?[index] =
                Outcome::StorageFailed;
            return Err(OutboundError::NotSent);
        }
        self.outcomes.lock().map_err(|_| OutboundError::NotSent)?[index] = Outcome::Pending;
        let result = request.await;
        let observed = match &result {
            Ok(OutboundReceipt::ServerAcknowledged(receipt)) => {
                Outcome::Acknowledged(MessageReference::acknowledged(receipt))
            }
            Ok(OutboundReceipt::ModerationAcknowledged) => Outcome::ModerationAcknowledged,
            Err(OutboundError::Rejected(status)) => Outcome::Rejected(*status),
            Err(OutboundError::NotSent | OutboundError::Unavailable) => {
                Outcome::NotSubmitted("local-refusal")
            }
            Err(OutboundError::Cancelled) => Outcome::NotSubmitted("cancelled"),
            Err(OutboundError::TimeoutUnknown) => Outcome::Unknown("acknowledgment-timeout"),
            Err(OutboundError::InvalidAcknowledgment) => Outcome::Unknown("invalid-acknowledgment"),
            Err(OutboundError::TransportInterrupted) => Outcome::Unknown("transport-disconnected"),
            Err(OutboundError::CancelledUnknown) => Outcome::Unknown("cancelled-after-admission"),
            _ => Outcome::Unknown("delivery-unknown"),
        };
        self.outcomes
            .lock()
            .map_err(|_| OutboundError::DeliveryUnknown)?[index] = observed;
        result
    }
}

impl Outbound for EventWrites {
    fn moderate(
        &self,
        action: Moderation,
        cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'_, Result<OutboundReceipt, OutboundError>> {
        if action.room() != self.admission.room() {
            return Box::pin(async { Err(OutboundError::NotSent) });
        }
        Box::pin(self.attempt(self.adapter.moderate(action, cancel)))
    }

    fn native_bans(
        &self,
        room: RoomId,
        cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'_, Result<Vec<RoomMemberId>, OutboundError>> {
        if room != self.admission.room() {
            return Box::pin(async { Err(OutboundError::NotSent) });
        }
        self.adapter.native_bans(room, cancel)
    }

    fn kick_member<'a>(
        &'a self,
        room: RoomId,
        member: sculk_bot::RoomMemberId,
        cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        if room != self.admission.room() {
            return Box::pin(async { Err(OutboundError::NotSent) });
        }
        Box::pin(self.attempt(self.adapter.kick_member(room, member, cancel)))
    }

    fn send<'a>(
        &'a self,
        room: RoomId,
        text: &'a str,
        cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        if room != self.admission.room() {
            return Box::pin(async { Err(OutboundError::NotSent) });
        }
        Box::pin(self.attempt(self.adapter.send(room, text, cancel)))
    }

    fn send_message<'a>(
        &'a self,
        room: RoomId,
        message: &'a OutgoingMessage,
        cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        if room != self.admission.room() {
            return Box::pin(async { Err(OutboundError::NotSent) });
        }
        Box::pin(self.attempt(self.adapter.send_message(room, message, cancel)))
    }
}

pub(super) struct ReadOnly;

impl Outbound for ReadOnly {
    fn send<'a>(
        &'a self,
        _: RoomId,
        _: &'a str,
        _: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        Box::pin(async { Err(OutboundError::Unavailable) })
    }
}
