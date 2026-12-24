//! Certificate pinning for the API host, as Proton's own
//! apps do it: besides the usual checks, one certificate in a chain that
//! verifies, from the server's certificate to a trusted root, must have one
//! of Proton's published public keys. A mismatch blocks the
//! connection and is reported plainly; Connectivity then works as when offline.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};

/// Proton's SPKI pins (base64 SHA-256), from Proton's Android core library
/// (`protoncore_android`, `network/data/.../Constants.kt`, `DEFAULT_SPKI_PINS`).
pub const PROTON_PINS: [&str; 6] = [
    // api.[protonmail|protonvpn].ch, [verify|verify-api].[protonmail|protonvpn].com
    "drtmcR2kFkM8qJClsuWgUzxgBkePfRCkRpqUesyDmeE=", // current
    "YRGlaY0jyJ4Jw2/4M8FIftwbDIQfh8Sdro96CeEel54=", // hot backup
    "AfMENBVvOS8MnISprtvyPsjKlPooqh8nMB/pvCrpJpw=", // cold backup
    // proton.me
    "CT56BhOTmj5ZIPgb/xD5mH8rY3BLo/MlhP7oPyJUEDo=", // current
    "35Dx28/uzN3LeltkCBQ8RHK0tlNSa2kCpCRGNp34Gxc=", // hot backup
    "qYIukVc63DEITct8sFT7ebIq5qsWmuscaIKeJx+5J5A=", // cold backup
];

/// When [`PROTON_PINS`] were last checked against Proton's source, for
/// `Connectivity debug`.
pub const PINS_CHECKED: &str = "2026-10-23";

/// What a pin mismatch says (also how it's recognised in errors).
pub const MISMATCH: &str = "Proton's certificate didn't match; update Connectivity";

fn decode_pins(pins: &[&str]) -> Vec<[u8; 32]> {
    pins.iter()
        .filter_map(|pin| BASE64.decode(pin).ok()?.try_into().ok())
        .collect()
}

/// The usual web PKI checks, plus the pins for one host.
#[derive(Debug)]
struct PinnedVerifier {
    inner: Arc<WebPkiServerVerifier>,
    roots: Vec<TrustAnchor<'static>>,
    algorithms: WebPkiSupportedAlgorithms,
    host: String,
    pins: Vec<[u8; 32]>,
}

impl PinnedVerifier {
    fn new(
        roots: Vec<TrustAnchor<'static>>,
        provider: &Arc<CryptoProvider>,
        host: &str,
        pins: &[&str],
    ) -> Result<Self, String> {
        let store = rustls::RootCertStore {
            roots: roots.clone(),
        };
        let inner =
            WebPkiServerVerifier::builder_with_provider(Arc::new(store), Arc::clone(provider))
                .build()
                .map_err(|e| e.to_string())?;
        Ok(Self {
            inner,
            roots,
            algorithms: provider.signature_verification_algorithms,
            host: host.to_owned(),
            pins: decode_pins(pins),
        })
    }

    /// Whether a chain from `end_entity` to a trusted root has a pinned key.
    /// Only chains that verify count, not what the server sent: anyone can
    /// send Proton's real certificate along with their own.
    fn pinned_chain(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> bool {
        let Ok(cert) = webpki::EndEntityCert::try_from(end_entity) else {
            return false;
        };
        let pinned = |path: &webpki::VerifiedPath<'_>| {
            let anchor = sequence(path.anchor().subject_public_key_info.as_ref());
            let keys = std::iter::once(path.end_entity().subject_public_key_info().to_vec())
                .chain(
                    path.intermediate_certificates()
                        .map(|c| c.subject_public_key_info().to_vec()),
                )
                .chain(std::iter::once(anchor));
            let matches = keys
                .map(|key| <[u8; 32]>::from(Sha256::digest(key)))
                .any(|hash| self.pins.contains(&hash));
            // Any error that isn't fatal makes webpki try the next chain.
            if matches {
                Ok(())
            } else {
                Err(webpki::Error::UnknownIssuer)
            }
        };
        cert.verify_for_usage(
            self.algorithms.all,
            &self.roots,
            intermediates,
            now,
            webpki::KeyUsage::server_auth(),
            None,
            Some(&pinned),
        )
        .is_ok()
    }
}

/// A DER `SEQUENCE` around `content` (a trust anchor keeps only its key's
/// content; pins are of the whole `subjectPublicKeyInfo`).
fn sequence(content: &[u8]) -> Vec<u8> {
    let mut der = vec![0x30];
    match u32::try_from(content.len()) {
        Ok(len @ 0..0x80) => der.push(u8::try_from(len).expect("below 0x80")),
        Ok(len) => {
            let bytes = len.to_be_bytes();
            let skip = bytes.iter().take_while(|b| **b == 0).count();
            der.push(0x80 | u8::try_from(bytes.len() - skip).expect("at most 4"));
            der.extend_from_slice(&bytes[skip..]);
        }
        Err(_) => return Vec::new(),
    }
    der.extend_from_slice(content);
    der
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let verified = self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        )?;
        let pinned_host =
            matches!(server_name, ServerName::DnsName(name) if name.as_ref() == self.host);
        if pinned_host && !self.pinned_chain(end_entity, intermediates, now) {
            tracing::error!(host = %self.host, "{MISMATCH}");
            return Err(rustls::Error::General(MISMATCH.to_owned()));
        }
        Ok(verified)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// A TLS setup that pins `host` to Proton's keys.
pub(crate) fn tls_config(host: &str) -> Result<rustls::ClientConfig, String> {
    let provider = Arc::new(provider());
    let verifier = PinnedVerifier::new(
        webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        &provider,
        host,
        &PROTON_PINS,
    )?;
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

/// The ring provider: pure Rust to build, unlike aws-lc. Proton's servers and
/// its pins don't use the post-quantum key exchange that ring lacks.
#[allow(
    deprecated,
    reason = "deprecated only for lacking post-quantum key exchange"
)]
fn provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

#[cfg(test)]
mod tests {
    use super::provider;
    use std::sync::Arc;
    use std::time::Duration;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use rustls::client::danger::ServerCertVerifier;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};

    use super::{MISMATCH, PROTON_PINS, PinnedVerifier, decode_pins};

    /// A self-signed test certificate, and its key's pin (from `openssl`).
    const CERT: &str = "MIIBezCCASGgAwIBAgIUPUJqRWUQOha0DY1+9jrGYLBjqsQwCgYIKoZIzj0EAwIwEzERMA8GA1UEAwwIcGluLnRlc3QwHhcNMjYxMDIzMTEzODAzWhcNMzYxMDIwMTEzODAzWjATMREwDwYDVQQDDAhwaW4udGVzdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABIpO7nRg/7XUX0ZD37hOswNAyN23fY64MQN34GJ49jscDnaWiXf15S9vI7IBOqAnB9mJyUxsY6+sO+6wfnND6V6jUzBRMB0GA1UdDgQWBBRFLtD231yd8GrDF/v+eVvPEc33VjAfBgNVHSMEGDAWgBRFLtD231yd8GrDF/v+eVvPEc33VjAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0gAMEUCIF8yEl26J25LjTKxTZk7anpIQVcnvcjasKBm2wR4GA0aAiEAlPsMyS6DjROrtlnSpoUiyFwnn/hYiridD/geMcVK/fs=";
    const CERT_PIN: &str = "FcAMOq1lN+n5kSuAe/bpk/2Bdji94d8U8pRQ8obiswU=";
    /// A test root, and `api.pin.test`'s certificate signed by it (from
    /// `openssl`, valid until 2125), with their keys' pins.
    const ROOT: &str = "MIIBlzCCAT2gAwIBAgIUbth0tOmNe4Wvyjiz1gbx+V+Z8GIwCgYIKoZIzj0EAwIwGDEWMBQGA1UEAwwNcGluIHRlc3Qgcm9vdDAgFw0yNjEwMjcxNDQ0MjdaGA8yMTI2MTAwMzE0NDQyN1owGDEWMBQGA1UEAwwNcGluIHRlc3Qgcm9vdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABK9Mkp4AweYuwf7YA41jSe6Nw+fu2MO2dfGWpicUHC+JYwBOs/rZpRwvgItkKka4G0VexmJeqU2FVg3Zcs5XQ8qjYzBhMB0GA1UdDgQWBBR2mBHbJ0QjKQqCN/LjuQxlp3BkDDAfBgNVHSMEGDAWgBR2mBHbJ0QjKQqCN/LjuQxlp3BkDDAPBgNVHRMBAf8EBTADAQH/MA4GA1UdDwEB/wQEAwIBBjAKBggqhkjOPQQDAgNIADBFAiEA9Yn37m6KE3w8fNYnl4EYbZEBDnzhIZZ/EyOdS96oj6ICIDOSDuDRdCMN5pQg5adggDHG3dZo/merCQEH2MsTmM2N";
    const ROOT_PIN: &str = "GZfNx3gGK2arni71T7w3uI3E9dNdd2WlnriBc1KZrrE=";
    const LEAF: &str = "MIIBwzCCAWmgAwIBAgIUGOIGNdh4ePuNmfrYgyiQVK3sqJ4wCgYIKoZIzj0EAwIwGDEWMBQGA1UEAwwNcGluIHRlc3Qgcm9vdDAgFw0yNjEwMjcxNDQ0MjhaGA8yMTI1MDUyMTE0NDQyOFowFzEVMBMGA1UEAwwMYXBpLnBpbi50ZXN0MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE4ENPnpPww0vYnGUkW/oE16he1PkfpFBpOaUXCrgQ/Otlv5wukuFHNAnn4JApNg/bnTya6oqdX3z3RqErqHn/O6OBjzCBjDAMBgNVHRMBAf8EAjAAMA4GA1UdDwEB/wQEAwIHgDATBgNVHSUEDDAKBggrBgEFBQcDATAXBgNVHREEEDAOggxhcGkucGluLnRlc3QwHQYDVR0OBBYEFM7oXiQAZN7E9cVNkzUicWEc8uNGMB8GA1UdIwQYMBaAFHaYEdsnRCMpCoI38uO5DGWncGQMMAoGCCqGSM49BAMCA0gAMEUCIDyot+Dt64TDFngB9qwkTCa4ua7hYbMlxVFlhzyIQjhcAiEAqU6uZkliZml0fyjO+1EbG69hOK1ouU1ybT36nP3JlUo=";
    const LEAF_PIN: &str = "Gn4OyPGYpOz81MxQLdnn3nuV7MKFpdrp6KM71gsB8SY=";

    fn der(base64: &str) -> CertificateDer<'static> {
        CertificateDer::from(BASE64.decode(base64).expect("test certificate"))
    }

    /// Checks `api.pin.test`'s certificate, sent with `intermediates`, with
    /// the test root as the only trusted one.
    fn check(pins: &[&str], intermediates: &[CertificateDer<'_>]) -> Result<(), rustls::Error> {
        let provider = Arc::new(provider());
        let root = der(ROOT);
        let anchor = webpki::anchor_from_trusted_cert(&root)
            .expect("test root")
            .to_owned();
        let verifier =
            PinnedVerifier::new(vec![anchor], &provider, "api.pin.test", pins).expect("verifier");
        let now = UnixTime::since_unix_epoch(Duration::from_secs(1_900_000_000));
        let name = ServerName::try_from("api.pin.test").expect("name");
        verifier
            .verify_server_cert(&der(LEAF), intermediates, &name, &[], now)
            .map(drop)
    }

    #[test]
    fn the_chain_that_verifies_must_have_a_pinned_key() {
        assert!(check(&[LEAF_PIN], &[]).is_ok(), "the server's own key");
        assert!(check(&[ROOT_PIN], &[]).is_ok(), "the root's key");
        let refused = check(&PROTON_PINS, &[]).expect_err("not Proton's");
        assert!(refused.to_string().contains(MISMATCH), "{refused}");
        // A pinned certificate sent along, but not part of the chain.
        let sent_along = check(&[CERT_PIN], &[der(CERT)]).expect_err("not in the chain");
        assert!(sent_along.to_string().contains(MISMATCH), "{sent_along}");
        assert_eq!(decode_pins(&PROTON_PINS).len(), 6, "every pin decodes");
    }

    #[test]
    fn the_pinned_https_setup_builds() {
        assert!(super::tls_config("drive-api.proton.me").is_ok());
        assert!(
            crate::ApiClient::new(
                crate::ApiClientConfig::default(),
                Arc::new(account_guard::OpenGate)
            )
            .is_ok()
        );
    }
}
