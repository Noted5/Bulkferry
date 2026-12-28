//! Random values, passwords, and the key of the server.

use argon2::{Argon2, PasswordHasher as _, PasswordVerifier as _, password_hash::phc::PasswordHash};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::hmac;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::path::Path;
use tokio::sync::Semaphore;

/// Without characters that look alike.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    aws_lc_rs::rand::fill(&mut bytes).expect("the system has no random numbers");
    bytes
}

fn letters<const N: usize>() -> String {
    random::<N>()
        .iter()
        .map(|byte| LETTERS[usize::from(byte % 32)] as char)
        .collect()
}

/// 80 random bits, for the names of things and for links.
pub fn id() -> String {
    letters::<16>()
}

/// 50 random bits in two groups, for people to type.
pub fn code() -> String {
    format!("{}-{}", letters::<5>(), letters::<5>())
}

/// What a person typed, without spaces, dashes and capital letters.
pub fn plain_code(typed: &str) -> String {
    typed
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn token(prefix: &str) -> String {
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(random::<32>()))
}

/// Tokens are stored like this only. They are long and random, so a fast hash is enough.
pub fn fingerprint(token: &str) -> Vec<u8> {
    blake3::hash(token.as_bytes()).as_bytes().to_vec()
}

pub fn same(a: &[u8], b: &[u8]) -> bool {
    aws_lc_rs::constant_time::verify_slices_are_equal(a, b).is_ok()
}

/// Protects authenticator secrets in the database and signs the cookies of unlocked shares.
#[derive(Clone)]
pub struct Key(pub [u8; 32]);

impl Key {
    pub fn load_or_create(file: &Path) -> std::io::Result<Self> {
        match std::fs::read(file) {
            Ok(bytes) => bytes
                .try_into()
                .map(Self)
                .map_err(|_| std::io::Error::other("the key file is damaged")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = Self(random());
                write_private(file, &key.0)?;
                Ok(key)
            }
            Err(e) => Err(e),
        }
    }

    pub fn sign(&self, purpose: &str, data: &str) -> String {
        let mut hasher = blake3::Hasher::new_keyed(&self.0);
        for part in [purpose, data] {
            hasher.update(&(part.len() as u64).to_le_bytes());
            hasher.update(part.as_bytes());
        }
        URL_SAFE_NO_PAD.encode(hasher.finalize().as_bytes())
    }

    pub fn seal(&self, purpose: &str, secret: &[u8]) -> Vec<u8> {
        let nonce: [u8; NONCE_LEN] = random();
        let mut sealed = secret.to_vec();
        self.cipher()
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(purpose.as_bytes()),
                &mut sealed,
            )
            .expect("short values can be encrypted");
        [&nonce[..], &sealed].concat()
    }

    /// `None` if the data was changed or belongs to another key.
    pub fn open(&self, purpose: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, data) = sealed.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut data = data.to_vec();
        let secret = self
            .cipher()
            .open_in_place(nonce, Aad::from(purpose.as_bytes()), &mut data)
            .ok()?;
        Some(secret.to_vec())
    }

    fn cipher(&self) -> LessSafeKey {
        LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &self.0).expect("the key has the right length"))
    }
}

/// A file that only the user of the server can read, and that is complete or not there.
pub fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let temporary = file.with_extension("new");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&temporary)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(temporary, file)
}

/// Each check needs 19 MB for a moment. More at once would let strangers fill the memory.
static HASHING: Semaphore = Semaphore::const_new(2);

pub async fn hashing<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let _turn = HASHING.acquire().await.expect("never closed");
    tokio::task::spawn_blocking(work).await.expect("hashing does not panic")
}

pub async fn hash_password(password: &str) -> String {
    let password = password.to_owned();
    hashing(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .expect("valid parameters")
            .to_string()
    })
    .await
}

const NOBODY: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$YnVsa3NoYXJlLW5vYm9keQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// Without a hash it takes as long and says no, so nobody can tell which names exist, or which have no password.
pub async fn check_password(password: &str, hash: Option<&str>) -> bool {
    let hash = hash.filter(|hash| !hash.is_empty());
    let known = hash.is_some();
    let (password, hash) = (password.to_owned(), hash.unwrap_or(NOBODY).to_owned());
    let fits = hashing(move || {
        PasswordHash::new(&hash).is_ok_and(|hash| Argon2::default().verify_password(password.as_bytes(), &hash).is_ok())
    })
    .await;
    fits && known
}

/// Codes of authenticator apps: RFC 6238 with SHA-1, 6 digits and 30 seconds, which every app knows.
pub mod totp {
    use super::{LETTERS32, hmac};

    pub const STEP_SECONDS: i64 = 30;

    pub fn code(secret: &[u8], step: i64) -> String {
        let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
        let tag = hmac::sign(&key, &step.to_be_bytes());
        let bytes = tag.as_ref();
        let start = usize::from(bytes[bytes.len() - 1] & 15);
        let number = u32::from_be_bytes([bytes[start] & 127, bytes[start + 1], bytes[start + 2], bytes[start + 3]]);
        format!("{:06}", number % 1_000_000)
    }

    /// The step of a valid code. Each code works once, and clocks may differ by 30 seconds.
    pub fn check(secret: &[u8], typed: &str, now_ms: i64, last: i64) -> Option<i64> {
        let typed: String = typed.chars().filter(char::is_ascii_digit).collect();
        let now = now_ms / 1000 / STEP_SECONDS;
        (now - 1..=now + 1).find(|step| *step > last && super::same(code(secret, *step).as_bytes(), typed.as_bytes()))
    }

    pub fn base32(bytes: &[u8]) -> String {
        bytes
            .chunks(5)
            .flat_map(|chunk| {
                let mut block = [0; 8];
                block[3..3 + chunk.len()].copy_from_slice(chunk);
                let bits = u64::from_be_bytes(block);
                (0..(chunk.len() * 8).div_ceil(5)).map(move |i| LETTERS32[(bits >> (35 - 5 * i) & 31) as usize] as char)
            })
            .collect()
    }
}
const LETTERS32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticator_codes_match_the_standard() {
        // RFC 6238, appendix B, last 6 of the 8 digits
        let secret = b"12345678901234567890";
        for (seconds, expected) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_234_567_890, "005924"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(totp::code(secret, seconds / totp::STEP_SECONDS), expected);
        }
        let now = 59_000;
        assert_eq!(totp::check(secret, "287 082", now, 0), Some(1));
        assert_eq!(totp::check(secret, "287082", now, 1), None, "a code works only once");
        assert_eq!(totp::check(secret, "287082", now + 90_000, 0), None, "an old code");
        assert_eq!(totp::check(secret, "", now, 0), None);
    }

    #[test]
    fn base32_matches_the_standard() {
        for (plain, expected) in [
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(totp::base32(plain.as_bytes()), expected);
        }
    }

    #[test]
    fn sealed_values_open_only_with_the_same_key_and_purpose() {
        let key = Key(random());
        let mut sealed = key.seal("totp", b"secret");
        assert_eq!(key.open("totp", &sealed).as_deref(), Some(&b"secret"[..]));
        assert_eq!(key.open("other", &sealed), None);
        assert_eq!(Key(random()).open("totp", &sealed), None);
        *sealed.last_mut().unwrap() ^= 1;
        assert_eq!(key.open("totp", &sealed), None);
        assert_eq!(key.open("totp", b"short"), None);
    }

    #[tokio::test]
    async fn passwords() {
        let hash = hash_password("correct horse").await;
        assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(check_password("correct horse", Some(&hash)).await);
        assert!(!check_password("wrong", Some(&hash)).await);
        assert!(
            PasswordHash::new(NOBODY).is_ok(),
            "otherwise the answer would come too fast"
        );
        assert!(!check_password("anything", None).await);
    }

    #[test]
    fn codes_are_easy_to_type() {
        let code = code();
        assert_eq!(code.len(), 11);
        assert_eq!(plain_code(&format!(" {} ", code.to_uppercase())), code.replace('-', ""));
    }
}
