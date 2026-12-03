//! Asks Nexus who a key belongs to, and whether they have Premium.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::key::ApiKey;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub name: String,
    pub premium: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckError {
    Rejected,
    Unreachable(String),
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::Rejected => f.write_str("Nexus didn't accept the key. Sign in again."),
            CheckError::Unreachable(why) => write!(f, "Couldn't check the account with Nexus: {why}"),
        }
    }
}

#[derive(Deserialize)]
struct Reply {
    name: String,
    is_premium: bool,
}

pub fn check(url: &str, key: &ApiKey) -> Result<Account, CheckError> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        // Never carry the key to another address.
        .max_redirects(0)
        .user_agent("modlist-gui")
        .build();
    let unreachable = |e: ureq::Error| CheckError::Unreachable(e.to_string());
    let mut res = ureq::Agent::new_with_config(config)
        .get(url)
        .header("apikey", key.secret())
        .header("accept", "application/json")
        .call()
        .map_err(unreachable)?;
    match res.status().as_u16() {
        200 => {}
        401 => return Err(CheckError::Rejected),
        429 => return Err(CheckError::Unreachable("too many requests today. Try again later.".into())),
        n => return Err(CheckError::Unreachable(format!("the server answered with code {n}."))),
    }
    let body = res.body_mut().with_config().limit(64 * 1024).read_to_string().map_err(unreachable)?;
    // The reply repeats the key, so the text must not end up in an error.
    let r: Reply = serde_json::from_str(&body)
        .map_err(|_| CheckError::Unreachable("the answer wasn't understood.".into()))?;
    Ok(Account { name: r.name, premium: r.is_premium })
}
