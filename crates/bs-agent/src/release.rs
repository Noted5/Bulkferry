//! Where new versions come from, and how BulkShare knows that they are its own. The same on every system.
//! See decision 0003.

/// GitHub leads this to the newest finished release. Only a build for tests uses another one.
pub const ADDRESS: &str = match option_env!("BULKSHARE_TEST_UPDATES") {
    Some(address) => address,
    None => "https://github.com/Noted5/BulkShare/releases/latest/download",
};
/// The public half of the key, as 64 hex characters
const KEY: &str = match option_env!("BULKSHARE_TEST_KEY") {
    Some(key) => key,
    None => include_str!("../../../assets/update-key.txt"),
};
/// No list of files is longer.
pub const MAX_LIST: u64 = 1 << 20;
pub const MAX_PACKAGE: u64 = 500 << 20;

/// `None` as long as there is no key. Then no copy looks for updates.
pub fn key() -> Option<[u8; 32]> {
    bs_core::devices::parse_hex(KEY.trim())
}

/// Whether the key of BulkShare has signed exactly these bytes
pub fn signed(key: &[u8; 32], list: &[u8], signature: &[u8]) -> bool {
    let key = aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, key);
    key.verify(list, signature).is_ok()
}

/// Asks GitHub and nobody else. It hears nothing about this computer.
pub fn agent() -> ureq::Agent {
    use std::time::Duration;
    let config = ureq::Agent::config_builder()
        .https_only(ADDRESS.starts_with("https:"))
        .user_agent("BulkShare")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        // Slow, but not for ever.
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)));
    config.build().into()
}

/// Loads a file of a known content, and refuses everything else.
#[cfg(windows)]
pub fn known(address: &str, checksum: &str) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let answer = agent()
        .get(address)
        .call()
        .map_err(|_| "The server of Microsoft does not answer")?;
    let mut body = answer.into_body().into_reader().take(MAX_PACKAGE);
    let done = body.read_to_end(&mut bytes);
    done.map_err(|error| bs_core::text::reason(&error))?;
    let found = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &bytes);
    let expected: Option<[u8; 32]> = bs_core::devices::parse_hex(checksum);
    if expected.is_none_or(|expected| found.as_ref() != expected) {
        return Err("The downloaded file is not the expected one".into());
    }
    Ok(bytes)
}

pub fn open(agent: &ureq::Agent, name: &str) -> Result<ureq::Body, &'static str> {
    match agent.get(format!("{ADDRESS}/{name}")).call() {
        Ok(answer) => Ok(answer.into_body()),
        Err(ureq::Error::StatusCode(404)) => Err("There is no release yet"),
        Err(_) => Err("GitHub does not answer. Check the internet connection"),
    }
}

pub fn small(agent: &ureq::Agent, name: &str) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let mut body = open(agent, name)?.into_reader().take(MAX_LIST);
    let done = body.read_to_end(&mut bytes);
    done.map_err(|error| bs_core::text::reason(&error))?;
    Ok(bytes)
}

/// For somebody who had no window open while the new version came
pub fn installed() -> crate::Note {
    crate::Note {
        id: "updated".into(),
        title: format!("BulkShare {} is installed", bs_core::VERSION),
        body: "The update is done, and everything works as before".into(),
        buttons: crate::Buttons::None,
    }
}
