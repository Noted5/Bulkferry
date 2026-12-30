//! TLS 1.3 with certificates on both sides. The certificates are self-signed, so the
//! handshake only proves that a device owns its key. Who it is follows from the device ID.

use crate::identity::{Identity, device_id};
use crate::{ALPN, Error};
use bf_core::devices::DeviceId;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{CommonState, DigitallySignedStruct, DistinguishedName, SignatureScheme};
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

pub type Stream = TlsStream<TcpStream>;

#[derive(Debug)]
struct AnyDevice {
    provider: Arc<CryptoProvider>,
    /// Whether the other side must show a certificate
    required: bool,
}

impl AnyDevice {
    fn verify(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }
}

fn only_tls13() -> rustls::Error {
    rustls::Error::General("only TLS 1.3 is allowed".into())
}

impl ServerCertVerifier for AnyDevice {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(only_tls13())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for AnyDevice {
    fn client_auth_mandatory(&self) -> bool {
        self.required
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(only_tls13())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// HTTP, for devices with LocalSend
const WEB: &[u8] = b"http/1.1";

pub struct Tls {
    acceptor: TlsAcceptor,
    connector: TlsConnector,
}

impl Tls {
    pub fn new(identity: &Identity) -> Result<Self, rustls::Error> {
        Self::with(identity, ALPN, true)
    }

    /// The same identity for LocalSend. Its older versions do not show a certificate when they send.
    pub fn web(identity: &Identity) -> Result<Self, rustls::Error> {
        Self::with(identity, WEB, false)
    }

    fn with(identity: &Identity, protocol: &[u8], required: bool) -> Result<Self, rustls::Error> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let any = Arc::new(AnyDevice {
            provider: provider.clone(),
            required,
        });
        let versions = &[&rustls::version::TLS13];
        let certificate = || vec![identity.certificate.clone()];

        let mut server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(versions)?
            .with_client_cert_verifier(any.clone())
            .with_single_cert(certificate(), identity.key.clone_key())?;
        server.alpn_protocols = vec![protocol.to_vec()];
        server.send_tls13_tickets = 0;
        server.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});

        let mut client = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)?
            .dangerous()
            .with_custom_certificate_verifier(any)
            .with_client_auth_cert(certificate(), identity.key.clone_key())?;
        client.alpn_protocols = vec![protocol.to_vec()];
        client.resumption = rustls::client::Resumption::disabled();
        client.enable_sni = false;

        Ok(Self {
            acceptor: Arc::new(server).into(),
            connector: Arc::new(client).into(),
        })
    }

    pub async fn accept(&self, socket: TcpStream) -> Result<(Stream, DeviceId), Error> {
        let stream = self.acceptor.accept(socket).await.map_err(Error::lost)?;
        let id = other_side(stream.get_ref().1)?;
        Ok((stream.into(), id))
    }

    pub async fn connect(&self, socket: TcpStream) -> Result<(Stream, DeviceId), Error> {
        let stream = self.open(socket).await?;
        let id = other_side(stream.get_ref().1)?;
        Ok((stream, id))
    }

    /// `None` if the other side has not proven who it is
    pub async fn accept_web(&self, socket: TcpStream) -> Result<(Stream, Option<DeviceId>), Error> {
        let stream = self.acceptor.accept(socket).await.map_err(Error::lost)?;
        let id = certificate(stream.get_ref().1);
        Ok((stream.into(), id))
    }

    pub async fn connect_web(&self, socket: TcpStream) -> Result<(Stream, DeviceId), Error> {
        let stream = self.open(socket).await?;
        let id = certificate(stream.get_ref().1).ok_or_else(|| Error::protocol("no certificate"))?;
        Ok((stream, id))
    }

    async fn open(&self, socket: TcpStream) -> Result<Stream, Error> {
        let name = ServerName::try_from("bulkferry").expect("a valid name");
        let stream = self.connector.connect(name, socket).await.map_err(Error::lost)?;
        Ok(stream.into())
    }
}

fn certificate(connection: &CommonState) -> Option<DeviceId> {
    connection.peer_certificates()?.first().map(device_id)
}

fn other_side(connection: &CommonState) -> Result<DeviceId, Error> {
    if connection.alpn_protocol() != Some(ALPN) {
        return Err(Error::protocol("this is not Bulkferry"));
    }
    certificate(connection).ok_or_else(|| Error::protocol("no certificate"))
}
