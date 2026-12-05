pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const COMMIT: Option<&str> = option_env!("SCULK_DISTRIBUTION_COMMIT");
pub(crate) const BUILD: Option<&str> = option_env!("SCULK_BUILD_NUMBER");
pub(crate) const ATTEMPT: Option<&str> = option_env!("SCULK_BUILD_ATTEMPT");

pub(crate) fn display() -> String {
    match (option_env!("SCULK_RELEASE_KIND"), BUILD, ATTEMPT) {
        (Some("stable"), Some(_), Some(_)) => format!("v{VERSION}"),
        (Some("development"), Some(build), Some(attempt)) => {
            format!("v{VERSION}+dev.{build}.{attempt}")
        }
        _ => format!("v{VERSION}+local"),
    }
}

#[cfg(feature = "web")]
pub(crate) fn channel() -> &'static str {
    match option_env!("SCULK_RELEASE_KIND") {
        Some("stable") => "stable",
        Some("development") => "development",
        _ => "local",
    }
}
