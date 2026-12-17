//! Which TLS key exchange a request's connection negotiated (T956,
//! `spec/post-quantum-cryptography/vix.md`, rule 9: a fallback is seen).
//!
//! `ureq` keeps its `rustls` connection to itself, so the group cannot be
//! asked for after the handshake. Instead the agent is given the
//! `aws-lc-rs` provider with each key exchange group wrapped: the wrapper
//! forwards every call unchanged and notes the group whose key exchange
//! completes. Only that one completes, so this is the group the handshake
//! settled on, not the one offered first. Nothing is composed or chosen here:
//! the groups, their order and their arithmetic are `aws-lc-rs`'s.
//!
//! The note is per thread. `ureq` is blocking and handshakes on the thread
//! that sends the request, so [`take`] after a request on the same thread
//! reads that request's group.

use std::cell::Cell;
use std::sync::{Arc, LazyLock};

use rustls::crypto::{
    ActiveKeyExchange, CompletedKeyExchange, CryptoProvider, SharedSecret, SupportedKxGroup,
};
use rustls::ffdhe_groups::FfdheGroup;
use rustls::{NamedGroup, ProtocolVersion, SupportedProtocolVersion};

thread_local! {
    /// The group of the last key exchange completed on this thread.
    static NEGOTIATED: Cell<Option<NamedGroup>> = const { Cell::new(None) };
}

/// Forget any group noted on this thread, before a request.
pub(crate) fn reset() {
    NEGOTIATED.with(|n| n.set(None));
}

/// The group the last handshake on this thread completed, and forget it.
pub(crate) fn take() -> Option<NamedGroup> {
    NEGOTIATED.with(Cell::take)
}

fn note(group: NamedGroup) {
    NEGOTIATED.with(|n| n.set(Some(group)));
}

/// A key exchange group that notes when its key exchange completes.
#[derive(Debug)]
struct Noting(&'static dyn SupportedKxGroup);

/// `aws-lc-rs`'s groups, each wrapped, in `aws-lc-rs`'s order.
static GROUPS: LazyLock<Vec<Noting>> = LazyLock::new(|| {
    rustls::crypto::aws_lc_rs::default_provider()
        .kx_groups
        .into_iter()
        .map(Noting)
        .collect()
});

/// The `aws-lc-rs` provider (the hybrid `X25519MLKEM768` offered first)
/// with every key exchange group noting the one that completes.
pub(crate) fn provider() -> Arc<CryptoProvider> {
    let groups: &'static [Noting] = &GROUPS;
    Arc::new(CryptoProvider {
        kx_groups: groups.iter().map(as_dyn).collect(),
        ..rustls::crypto::aws_lc_rs::default_provider()
    })
}

/// `group` as the trait object a provider lists.
fn as_dyn(group: &'static Noting) -> &'static dyn SupportedKxGroup {
    group
}

impl SupportedKxGroup for Noting {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, rustls::Error> {
        Ok(Box::new(Active(self.0.start()?)))
    }

    fn start_and_complete(
        &self,
        peer_pub_key: &[u8],
    ) -> Result<CompletedKeyExchange, rustls::Error> {
        let done = self.0.start_and_complete(peer_pub_key)?;
        note(done.group);
        Ok(done)
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        self.0.ffdhe_group()
    }

    fn name(&self) -> NamedGroup {
        self.0.name()
    }

    fn fips(&self) -> bool {
        self.0.fips()
    }

    fn usable_for_version(&self, version: ProtocolVersion) -> bool {
        self.0.usable_for_version(version)
    }
}

/// A started key exchange that notes its group when it completes.
struct Active(Box<dyn ActiveKeyExchange>);

impl ActiveKeyExchange for Active {
    fn complete(self: Box<Self>, peer_pub_key: &[u8]) -> Result<SharedSecret, rustls::Error> {
        let group = self.0.group();
        let secret = self.0.complete(peer_pub_key)?;
        note(group);
        Ok(secret)
    }

    fn complete_for_tls_version(
        self: Box<Self>,
        peer_pub_key: &[u8],
        tls_version: &SupportedProtocolVersion,
    ) -> Result<SharedSecret, rustls::Error> {
        let group = self.0.group();
        let secret = self.0.complete_for_tls_version(peer_pub_key, tls_version)?;
        note(group);
        Ok(secret)
    }

    fn hybrid_component(&self) -> Option<(NamedGroup, &[u8])> {
        self.0.hybrid_component()
    }

    fn complete_hybrid_component(
        self: Box<Self>,
        peer_pub_key: &[u8],
    ) -> Result<SharedSecret, rustls::Error> {
        // The server chose the classical half of the hybrid offer (a peer
        // without the hybrid): that half's group is what was negotiated.
        let group = self.0.hybrid_component().map(|(g, _)| g);
        let secret = self.0.complete_hybrid_component(peer_pub_key)?;
        if let Some(group) = group {
            note(group);
        }
        Ok(secret)
    }

    fn pub_key(&self) -> &[u8] {
        self.0.pub_key()
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        self.0.ffdhe_group()
    }

    fn group(&self) -> NamedGroup {
        self.0.group()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrapped_provider_keeps_aws_lc_rs_groups_in_order() {
        let plain: Vec<NamedGroup> = rustls::crypto::aws_lc_rs::default_provider()
            .kx_groups
            .iter()
            .map(|g| g.name())
            .collect();
        let wrapped: Vec<NamedGroup> = provider().kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(wrapped, plain);
        assert_eq!(wrapped.first(), Some(&NamedGroup::X25519MLKEM768));
    }

    #[test]
    fn a_completed_exchange_is_noted_and_taken_once() {
        reset();
        let x25519 = provider()
            .kx_groups
            .iter()
            .copied()
            .find(|g| g.name() == NamedGroup::X25519)
            .unwrap();
        let peer = x25519.start().unwrap();
        let ours = x25519.start().unwrap();
        assert_eq!(take(), None, "starting is not negotiating");
        ours.complete(peer.pub_key()).unwrap();
        assert_eq!(take(), Some(NamedGroup::X25519));
        assert_eq!(take(), None);
    }

    /// Run an in-memory handshake between a client on [`provider`] and a
    /// server offering only `server_groups` (all of `aws-lc-rs`'s when
    /// empty) and `versions`; the noted group, checked against the group
    /// `rustls` itself reports for the client connection.
    fn handshake(
        server_groups: &[NamedGroup],
        versions: &[&'static SupportedProtocolVersion],
    ) -> Option<NamedGroup> {
        use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
        use rustls::{
            ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection,
        };

        let minted = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let cert = minted.cert.der().clone();
        let key =
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(minted.signing_key.serialize_der()));
        let mut server_provider = rustls::crypto::aws_lc_rs::default_provider();
        if !server_groups.is_empty() {
            server_provider
                .kx_groups
                .retain(|g| server_groups.contains(&g.name()));
        }
        let server = ServerConfig::builder_with_provider(Arc::new(server_provider))
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], key)
            .unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(cert).unwrap();
        let client = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = ServerName::try_from("localhost").unwrap();
        let mut c = ClientConnection::new(Arc::new(client), name).unwrap();
        let mut s = ServerConnection::new(Arc::new(server)).unwrap();
        reset();
        for _ in 0..20 {
            if !c.is_handshaking() && !s.is_handshaking() {
                break;
            }
            let mut wire = Vec::new();
            c.write_tls(&mut wire).unwrap();
            s.read_tls(&mut wire.as_slice()).unwrap();
            s.process_new_packets().unwrap();
            wire.clear();
            s.write_tls(&mut wire).unwrap();
            c.read_tls(&mut wire.as_slice()).unwrap();
            c.process_new_packets().unwrap();
        }
        assert!(!c.is_handshaking(), "the handshake did not finish");
        let noted = take();
        assert_eq!(
            noted,
            c.negotiated_key_exchange_group()
                .map(SupportedKxGroup::name)
        );
        noted
    }

    #[test]
    fn a_server_with_the_hybrid_negotiates_it() {
        let all = &[&rustls::version::TLS13, &rustls::version::TLS12];
        assert_eq!(handshake(&[], all), Some(NamedGroup::X25519MLKEM768));
    }

    #[test]
    fn a_server_without_the_hybrid_is_seen_falling_back() {
        let tls13 = &[&rustls::version::TLS13];
        // The classical half of the hybrid offer (no second round trip).
        assert_eq!(
            handshake(&[NamedGroup::X25519], tls13),
            Some(NamedGroup::X25519)
        );
        // A group not offered first: the server asks again (HelloRetryRequest).
        assert_eq!(
            handshake(&[NamedGroup::secp384r1], tls13),
            Some(NamedGroup::secp384r1)
        );
        // TLS 1.2 has no hybrid at all: the first group in `aws-lc-rs`'s
        // order that TLS 1.2 can use (`secp384r1` since rustls 0.23.48,
        // `X25519` before), whichever that is.
        let first_for_tls12 = provider()
            .kx_groups
            .iter()
            .find(|g| g.usable_for_version(ProtocolVersion::TLSv1_2))
            .map(|g| g.name());
        assert_ne!(first_for_tls12, Some(NamedGroup::X25519MLKEM768));
        assert_eq!(handshake(&[], &[&rustls::version::TLS12]), first_for_tls12);
    }
}
