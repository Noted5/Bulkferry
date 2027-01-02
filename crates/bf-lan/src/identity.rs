//! The key and certificate that make this device recognisable.

use bf_core::devices::DeviceId;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::io::{Error, ErrorKind, Write as _};
use std::path::Path;

pub struct Identity {
    pub id: DeviceId,
    pub(crate) certificate: CertificateDer<'static>,
    pub(crate) key: PrivateKeyDer<'static>,
}

impl Identity {
    /// Reads the identity from `folder` and creates it on first use.
    pub fn load_or_create(folder: &Path) -> std::io::Result<Self> {
        let (key_path, certificate_path) = (folder.join("device.key"), folder.join("device.crt"));
        match (std::fs::read(&key_path), std::fs::read(&certificate_path)) {
            (Ok(key), Ok(certificate)) => Ok(Self::new(certificate, key)),
            (Err(a), Err(b)) if a.kind() == ErrorKind::NotFound && b.kind() == ErrorKind::NotFound => {
                let (certificate, key) = create().map_err(Error::other)?;
                std::fs::create_dir_all(folder)?;
                // Half an identity after a power cut would keep the app from starting for ever.
                write_private(&key_path, &key)?;
                write_private(&certificate_path, &certificate)?;
                Ok(Self::new(certificate, key))
            }
            // Never replace half an identity without asking: other devices would no longer know this one.
            (Err(error), _) | (_, Err(error)) => Err(Error::new(
                error.kind(),
                format!("The device identity in {} is incomplete: {error}", folder.display()),
            )),
        }
    }

    fn new(certificate: Vec<u8>, key: Vec<u8>) -> Self {
        let certificate = CertificateDer::from(certificate);
        Self {
            id: device_id(&certificate),
            certificate,
            key: PrivatePkcs8KeyDer::from(key).into(),
        }
    }
}

pub(crate) fn device_id(certificate: &CertificateDer<'_>) -> DeviceId {
    let mut hash = sha256();
    hash.update(certificate);
    DeviceId(hash.finish().as_ref().try_into().expect("SHA-256 has 32 bytes"))
}

/// The one that TLS uses anyway
pub(crate) fn sha256() -> Box<dyn rustls::crypto::hash::Context> {
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256;
    suite.tls13().expect("a TLS 1.3 suite").common.hash_provider.start()
}

fn create() -> Result<(Vec<u8>, Vec<u8>), rcgen::Error> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
    let mut params = rcgen::CertificateParams::new(Vec::new())?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Bulkferry device");
    Ok((params.self_signed(&key)?.der().to_vec(), key.serialize_der()))
}

/// Returns when the file is really on the disk.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_stays_the_same_and_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let first = Identity::load_or_create(dir.path()).unwrap();
        assert_eq!(Identity::load_or_create(dir.path()).unwrap().id, first.id);
        std::fs::remove_file(dir.path().join("device.crt")).unwrap();
        assert!(Identity::load_or_create(dir.path()).is_err());
        let other = tempfile::tempdir().unwrap();
        assert_ne!(Identity::load_or_create(other.path()).unwrap().id, first.id);
    }
}
