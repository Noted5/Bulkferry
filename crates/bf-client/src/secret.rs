//! Encrypts files before they leave this computer. Only the link has the key, behind its `#`.
//! The website does the same in `web/apps/server/src/secret/format.ts`, and `docs/encrypted-links.md` describes it.

use crate::Fail;
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bf_core::sources::Source;
use serde_json::json;

/// One piece of an encrypted file: 12 bytes of chance, the content, and 16 bytes that show every change
pub const PIECE: u64 = 1 << 20;
const EXTRA: u64 = 12 + 16;
/// So much of the file is in one piece.
pub const INSIDE: u64 = PIECE - EXTRA;

pub fn sealed_size(size: u64) -> u64 {
    size + size.div_ceil(INSIDE) * EXTRA
}

fn chance<const N: usize>() -> Result<[u8; N], Fail> {
    let mut bytes = [0; N];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| Fail::Local("This computer has no random numbers".into()))?;
    Ok(bytes)
}

/// What stands behind the `#` of the link
pub fn new_secret() -> Result<String, Fail> {
    Ok(URL_SAFE_NO_PAD.encode(chance::<16>()?))
}

fn key_for(secret: &str, what: &str) -> Result<LessSafeKey, Fail> {
    let broken = || Fail::Local("The key of this link is damaged".into());
    let secret = URL_SAFE_NO_PAD.decode(secret).map_err(|_| broken())?;
    let base = Salt::new(HKDF_SHA256, &[]).extract(&secret);
    // The first name of this project. With another word here, no older link could be opened.
    let info = format!("bulkshare {what}");
    let info = [info.as_bytes()];
    let key = base.expand(&info, &AES_256_GCM).map_err(|_| broken())?;
    Ok(LessSafeKey::new(UnboundKey::from(key)))
}

/// Every file has a key of its own. `n`: its name on the server, starting with 1
pub fn file_key(secret: &str, n: usize) -> Result<LessSafeKey, Fail> {
    key_for(secret, &format!("file 1 {n}"))
}

/// Appends the encrypted piece to `out`. Its place in the file belongs to the seal, so pieces cannot change places.
pub fn seal_piece(key: &LessSafeKey, index: u64, plain: &[u8], out: &mut Vec<u8>) -> Result<(), Fail> {
    let nonce = chance::<NONCE_LEN>()?;
    out.extend_from_slice(&nonce);
    let start = out.len();
    out.extend_from_slice(plain);
    let tag = key.seal_in_place_separate_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(index.to_le_bytes()),
        &mut out[start..],
    );
    let tag = tag.map_err(|_| Fail::Local("The files cannot be encrypted".into()))?;
    out.extend_from_slice(tag.as_ref());
    Ok(())
}

/// `None` if anything about it was changed
pub fn open_piece(key: &LessSafeKey, index: u64, sealed: &[u8]) -> Option<Vec<u8>> {
    let (nonce, data) = sealed.split_at_checked(NONCE_LEN)?;
    let mut data = data.to_vec();
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let plain = key.open_in_place(nonce, Aad::from(index.to_le_bytes()), &mut data);
    Some(plain.ok()?.to_vec())
}

/// The names and sizes, for the server to keep. It gets only numbers besides.
pub fn seal_info(secret: &str, files: &[Source]) -> Result<String, Fail> {
    let files: Vec<_> = files
        .iter()
        .map(|file| json!([file.path, file.size, file.modified]))
        .collect();
    let plain = json!({ "v": 1, "title": "", "message": "", "files": files }).to_string();
    let mut out = Vec::with_capacity(plain.len() + EXTRA as usize);
    seal_piece(&key_for(secret, "info 1")?, 0, plain.as_bytes(), &mut out)?;
    Ok(URL_SAFE_NO_PAD.encode(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "AAECAwQFBgcICQoLDA0ODw";

    /// Written by the code of the website
    #[test]
    fn the_website_and_the_app_mean_the_same() {
        let info = "XvvsU-0GSTD6DcSEkKCOWzm8KDMFNCZ4weJMyXlYMR1xwW40BpCvjA0fQ3gEVug689V18whDmrm0RbCKJoiiyFA-N-yzcRdvmFSDYFBnx6KxPmQfpGWTROjMV4MRL4twY86aSC6Z78qoksHaCXbss063aTUdw7MAjHV5xw";
        let info = open_piece(
            &key_for(SECRET, "info 1").unwrap(),
            0,
            &URL_SAFE_NO_PAD.decode(info).unwrap(),
        );
        let info: serde_json::Value = serde_json::from_slice(&info.unwrap()).unwrap();
        assert_eq!(
            info,
            json!({ "v": 1, "title": "Größe", "message": "a\nb", "files": [["Trip/a.txt", 5, 1_700_000_000_000_i64], ["b", 0, null]] })
        );
        let piece = "4bf819dee153b3215acd5fffc87eab0bb40f252669d3425f5844ae6305730c6d02";
        let piece: Vec<u8> = (0..piece.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&piece[i..i + 2], 16).unwrap())
            .collect();
        let key = file_key(SECRET, 2).unwrap();
        assert_eq!(open_piece(&key, 1, &piece).unwrap(), b"hello");
        // Another place, another file, or one changed bit
        assert!(open_piece(&key, 0, &piece).is_none());
        assert!(open_piece(&file_key(SECRET, 1).unwrap(), 1, &piece).is_none());
        let mut changed = piece.clone();
        changed[14] ^= 1;
        assert!(open_piece(&key, 1, &changed).is_none());
        let sizes = [0, 1, 1_048_548, 1_048_549, 5_000_000_000].map(sealed_size);
        assert_eq!(sizes, [0, 29, 1_048_576, 1_048_605, 5_000_133_532]);
    }

    #[test]
    fn the_same_content_looks_different_every_time() {
        let key = file_key(SECRET, 1).unwrap();
        let (mut one, mut two) = (Vec::new(), Vec::new());
        seal_piece(&key, 0, b"hello", &mut one).unwrap();
        seal_piece(&key, 0, b"hello", &mut two).unwrap();
        assert_ne!(one, two);
        assert_eq!(open_piece(&key, 0, &one).unwrap(), b"hello");
        assert_ne!(new_secret().unwrap(), new_secret().unwrap());
        assert_eq!(new_secret().unwrap().len(), 22);
    }
}
