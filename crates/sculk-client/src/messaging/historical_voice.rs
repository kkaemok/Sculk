use super::{InvalidMessage, Message};

/// Historical node-kakao `LIVETALK` invitation metadata. This is a message
/// attachment, with no evidence of a current Voice Room lifecycle transition.
/// Signaling endpoints and credentials are intentionally absent from the API.
#[derive(Clone, PartialEq, Eq)]
pub struct HistoricalLiveTalk {
    pub call_id: String,
    pub title: Option<String>,
    /// Raw source value. The reference does not specify its unit.
    pub start_time: Option<i64>,
    /// Raw source value. The reference does not specify its unit.
    pub duration: i64,
}

impl std::fmt::Debug for HistoricalLiveTalk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HistoricalLiveTalk([REDACTED])")
    }
}

impl Message {
    /// Inspect a bounded type-52 `linvite` payload without network access.
    pub fn historical_live_talk(&self) -> Result<Option<HistoricalLiveTalk>, InvalidMessage> {
        if self.kind.wire_type() != 52 {
            return Ok(None);
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Wire {
            #[serde(rename = "type")]
            kind: String,
            call_id: String,
            title: Option<String>,
            start_time: Option<i64>,
            duration: i64,
        }
        let payload = self
            .attachment()
            .filter(|payload| payload.len() <= 4096)
            .ok_or(InvalidMessage)?;
        let wire: Wire = serde_json::from_str(payload).map_err(|_| InvalidMessage)?;
        if wire.kind != "linvite" {
            return Ok(None);
        }
        if wire.call_id.is_empty()
            || wire.call_id.len() > 256
            || wire.call_id.chars().any(char::is_control)
            || wire
                .title
                .as_ref()
                .is_some_and(|title| title.len() > 512 || title.contains('\0'))
            || wire.start_time.is_some_and(|time| time < 0)
            || wire.duration < 0
        {
            return Err(InvalidMessage);
        }
        Ok(Some(HistoricalLiveTalk {
            call_id: wire.call_id,
            title: wire.title,
            start_time: wire.start_time,
            duration: wire.duration,
        }))
    }
}
