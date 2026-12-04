//! Read-only, credential-free view of the configured account recovery ledger.
use serde_json::{json, Value};
use std::{io::ErrorKind, path::Path};

pub(crate) fn recovery(path: &Path) -> Value {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => json!({"state":"unconfigured"}),
        _ => match sculk_auth_client::recovery_status(path) {
            Ok(status) => json!(status),
            Err(_) => {
                json!({"state":"unavailable","reason":"private-profile-or-recovery-ledger-unavailable"})
            }
        },
    }
}
