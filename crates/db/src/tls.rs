//! TLS for the drivers: `rustls` with the `ring` provider (nothing to ship on Windows). `verify-full` checks the
//! server's certificate and name against the public roots and the profile's authority; `require` and `prefer` encrypt
//! without proving who answers (as `psql` does).
use absinthe_i18n::tr;
use std::path::Path;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{ring, WebPkiSupportedAlgorithms};
use rustls::pki_types::{pem::PemObject, CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};

use crate::driver::DbError;
use crate::profile::SslMode;

/// What a profile without an explicit choice gets: encryption when the server offers it for this computer, and full
/// verification for any other host (nothing is sent in clear over the network by default).
pub fn default_ssl(host: &str, tunneled: bool) -> SslMode {
    let local = tunneled || host == "localhost" || host == "::1" || host == "[::1]" || host.starts_with("127.");
    if local { SslMode::Prefer } else { SslMode::VerifyFull }
}

#[derive(Debug)]
struct NoVerify(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for NoVerify {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, s: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, s, &self.0)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, s: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, s, &self.0)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

// shortcut: the `ring` provider has no post-quantum key exchange (rustls marks its default deprecated for that): fine for
// database links today; revisit when `ring` gains it or when moving to `aws-lc-rs`.
#[allow(deprecated)]
pub fn client_config(mode: SslMode, ca: Option<&Path>) -> Result<ClientConfig, DbError> {
    let provider = Arc::new(ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().map_err(|e| DbError::new(e.to_string()))?;
    if mode != SslMode::VerifyFull {
        return Ok(builder.dangerous().with_custom_certificate_verifier(Arc::new(NoVerify(provider.signature_verification_algorithms))).with_no_client_auth());
    }
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(ca) = ca {
        for cert in CertificateDer::pem_file_iter(ca).map_err(|e| DbError::new(tr!("rs.db.tls.authority", a0 = ca.display(), e = e)))? {
            roots.add(cert.map_err(|e| DbError::new(e.to_string()))?).map_err(|e| DbError::new(e.to_string()))?;
        }
    }
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_host_defaults_to_verify_full() {
        assert_eq!(default_ssl("db.example.com", false), SslMode::VerifyFull);
        assert_eq!(default_ssl("10.0.0.5", false), SslMode::VerifyFull);
        assert_eq!(default_ssl("localhost", false), SslMode::Prefer);
        assert_eq!(default_ssl("127.0.0.1", false), SslMode::Prefer);
        assert_eq!(default_ssl("db.internal", true), SslMode::Prefer, "through a tunnel on this computer");
    }

    #[test]
    fn configs_build() {
        assert!(client_config(SslMode::Require, None).is_ok() && client_config(SslMode::VerifyFull, None).is_ok());
        assert!(client_config(SslMode::VerifyFull, Some(Path::new("/nope.pem"))).is_err());
    }
}
