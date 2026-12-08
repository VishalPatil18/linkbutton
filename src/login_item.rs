//! Open at login. Filled in by the login-item phase; a no-op for now.

pub fn apply(enabled: bool) -> Result<(), String> {
    log::debug!("login item preference: {enabled}");
    Ok(())
}
