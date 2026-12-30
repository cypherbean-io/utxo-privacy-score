//! The certificate you picked, and the check that the server has exactly that one
//! (`SPEC.md` 3.2).

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::{CertificateError, DigitallySignedStruct, Error, SignatureScheme};

use crate::Refusal;

/// The largest certificate file, in bytes.
const MAX_SIZE: usize = 64_000;

/// Reads the text of a certificate file (PEM). The first certificate in it counts.
pub(crate) fn read(file: &str) -> Result<CertificateDer<'static>, Refusal> {
    if file.len() > MAX_SIZE {
        return Err(Refusal::CertificateTooLarge);
    }
    // In every kind of PEM key file, also the encrypted ones.
    if file.contains("PRIVATE KEY") {
        return Err(Refusal::PrivateKey);
    }
    let certificate =
        CertificateDer::from_pem_slice(file.as_bytes()).map_err(|_| Refusal::NoCertificate)?;
    // The handshake parses it the same way. Doing it now tells a certificate that can never work
    // from a server that is the wrong one.
    match ParsedCertificate::try_from(&certificate) {
        Ok(_) => Ok(certificate),
        Err(Error::InvalidCertificate(CertificateError::BadEncoding)) => {
            Err(Refusal::NoCertificate)
        }
        Err(_) => Err(Refusal::UnusableCertificate),
    }
}

/// Trusts one certificate and no other. Its names, dates and issuer don't matter.
#[derive(Debug)]
pub(crate) struct Exactly {
    pub(crate) certificate: CertificateDer<'static>,
    pub(crate) algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Exactly {
    fn verify_server_cert(
        &self,
        shown: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if *shown == self.certificate {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    // A certificate is public, so anyone can show it. These two prove that the server holds its
    // private key as well.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, certificate, signature, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, certificate, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}
