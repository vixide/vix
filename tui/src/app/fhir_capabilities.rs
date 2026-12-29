//! Pre-write `CapabilityStatement` and SMART configuration discovery and
//! in-memory caching for the FHIR client (T1075).
//!
//! Kept beside `fhir_http.rs` so neither file approaches the smell-ratchet
//! ceiling. Everything discovered here lives in memory only on [`FhirNet`]
//! and is cleared by [`App::fhir_forget`] (`tools.fhir_clear`, workspace
//! switch, or destination change). Spec: `crates/vix-fhir/spec/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::collections::HashMap;
use std::sync::Arc;

use crate::fhir::net::BodyState;
use crate::fhir::{
    BuiltRequest, CapabilityDoc, CapabilityWarning, DiscoveredCapabilities, Interaction, Profile,
    SmartDoc, net, parse_capability_statement,
};

use super::super::{App, Confirm, ConfirmKind};
use super::{Exchange, Reply, process_env};

impl App {
    /// Override environment variable lookups used by the FHIR client (for
    /// example `FHIR_ID` / `FHIR_SECRET`), keeping tests hermetic without
    /// mutating process-global environment variables (T1075).
    #[must_use]
    pub fn with_fhir_env(mut self, vars: &[(&str, &str)]) -> Self {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        self.fhir_net.env_overrides = Some(Arc::new(map));
        self
    }

    /// Return a `Send + 'static` closure resolving FHIR environment variables
    /// from [`with_fhir_env`](Self::with_fhir_env) overrides, falling back to
    /// the process environment.
    pub(super) fn fhir_env_fn(&self) -> impl Fn(&str) -> Option<String> + Send + 'static {
        let overrides = self.fhir_net.env_overrides.as_ref().map(Arc::clone);
        move |name| {
            if let Some(map) = overrides.as_ref()
                && let Some(val) = map.get(name)
            {
                return Some(val.clone());
            }
            process_env(name)
        }
    }

    /// Whether a pre-write capability/SMART discovery probe is in flight.
    #[must_use]
    pub(in crate::app) fn fhir_probing(&self) -> bool {
        self.fhir_net.probe_rx.is_some()
    }

    /// Prepare a write confirmation: reuse cached discovery when it covers
    /// `profile`, or fetch `GET [base]/metadata` (and SMART discovery for
    /// authenticated profiles) on a background thread first. No write is sent
    /// before the user confirms with `y`.
    pub(super) fn fhir_prepare_write(
        &mut self,
        profile: Profile,
        built: BuiltRequest,
        exchange: Exchange,
    ) {
        if let Some(cached) = self
            .fhir_net
            .capabilities
            .get(&profile)
            .filter(|d| d.covers_profile(&profile))
            .cloned()
        {
            self.fhir_open_write_confirm(profile, built, exchange, Some(&cached));
            return;
        }
        self.status = t!(
            "status.fhir_sending_to",
            operation = "capabilities",
            destination = exchange.destination
        )
        .to_string();
        let probe_exchange = Exchange {
            interaction: Interaction::Capabilities,
            target: String::new(),
            destination: exchange.destination.clone(),
            if_match: None,
        };
        self.fhir_net.inflight = Some((probe_exchange, std::time::Instant::now()));
        self.fhir_net.pending_probe = Some((profile.clone(), built, exchange));
        let env_fn = self.fhir_env_fn();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let discovered = net::discover_capabilities(&profile, &env_fn);
            let _ = tx.send(discovered);
        });
        self.fhir_net.probe_rx = Some(rx);
    }

    /// Drain a finished pre-write capability discovery probe and open the
    /// write confirmation dialog.
    pub(super) fn poll_fhir_probe(&mut self) -> bool {
        let result = {
            let Some(rx) = self.fhir_net.probe_rx.as_ref() else {
                return false;
            };
            match rx.try_recv() {
                Ok(d) => Some(d),
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
            }
        };
        self.fhir_net.probe_rx = None;
        let _ = self.fhir_net.inflight.take();
        let Some((profile, built, exchange)) = self.fhir_net.pending_probe.take() else {
            return true;
        };
        if let Some(discovered) = result {
            if discovered.is_cacheable() {
                self.fhir_net
                    .capabilities
                    .insert(profile.clone(), discovered.clone());
            }
            self.fhir_open_write_confirm(profile, built, exchange, Some(&discovered));
        } else {
            self.fhir_open_write_confirm(profile, built, exchange, None);
        }
        true
    }

    /// Update the in-memory capability cache when an explicit `capabilities` /
    /// `metadata` request completes, preserving any cached SMART document.
    pub(super) fn fhir_note_capabilities_reply(&mut self, reply: &Reply) {
        if reply.state != BodyState::Complete {
            return;
        }
        let Some(exchange) = reply.exchange.as_ref() else {
            return;
        };
        if exchange.interaction != Interaction::Capabilities {
            return;
        }
        let Some(profile) = self.fhir_net.last_profile.clone() else {
            return;
        };
        let capability = if (200..300).contains(&reply.status) {
            match parse_capability_statement(&reply.body) {
                Ok(cs) => CapabilityDoc::Loaded(cs),
                Err(_) => CapabilityDoc::Malformed,
            }
        } else {
            CapabilityDoc::Missing {
                status: reply.status,
            }
        };
        let smart = self
            .fhir_net
            .capabilities
            .get(&profile)
            .map_or(SmartDoc::Skipped, |existing| existing.smart.clone());
        let discovered = DiscoveredCapabilities { capability, smart };
        if discovered.is_cacheable() {
            self.fhir_net.capabilities.insert(profile, discovered);
        }
    }

    /// Open `ConfirmKind::FhirWrite` on a single line (no embedded newlines),
    /// placing advertised FHIR version/auth methods and any capability
    /// warnings ahead of the base `confirm.fhir_write*` question so the
    /// `(y: send, n: cancel)` tail stays intact in every locale.
    pub(super) fn fhir_open_write_confirm(
        &mut self,
        profile: Profile,
        built: BuiltRequest,
        exchange: Exchange,
        discovered: Option<&DiscoveredCapabilities>,
    ) {
        let operation = exchange.operation();
        let destination = exchange.destination.clone();
        let base_question = match (&exchange.if_match, exchange.interaction) {
            (Some(version), _) => t!(
                "confirm.fhir_write_version",
                operation = operation,
                destination = destination,
                version = version
            ),
            (None, Interaction::Update) => t!(
                "confirm.fhir_write_unversioned",
                operation = operation,
                destination = destination
            ),
            (None, _) => t!(
                "confirm.fhir_write",
                operation = operation,
                destination = destination
            ),
        };
        let mut parts: Vec<String> = Vec::new();
        if let Some(disc) = discovered {
            let summary = advertised_summary(disc);
            let warnings: Vec<String> = disc
                .check_write(
                    &profile,
                    exchange.interaction,
                    exchange.resource_type(),
                    exchange.if_match.as_deref(),
                )
                .into_iter()
                .filter_map(warning_text)
                .collect();
            if let Some(text) = summary.as_ref() {
                parts.push(text.clone());
            }
            for w in &warnings {
                self.messages.warn(w.clone());
                parts.push(w.clone());
            }
            if let Some(first_warning) = warnings.first() {
                self.status.clone_from(first_warning);
            } else if let Some(text) = summary {
                self.status = text;
            }
        }
        parts.push(base_question.to_string());
        let message = parts.join(" ");
        self.confirm = Some(Confirm {
            message,
            paths: Vec::new(),
            kind: ConfirmKind::FhirWrite,
        });
        self.fhir_net.pending_write = Some((profile, built, exchange));
    }
}

/// Format the advertised FHIR version and auth methods as a localized clause.
fn advertised_summary(disc: &DiscoveredCapabilities) -> Option<String> {
    match (disc.fhir_version(), disc.advertised_auth_methods()) {
        (Some(fhir_version), Some(auth)) => Some(
            t!(
                "msg.fhir_advertised_version_auth",
                fhir_version = fhir_version,
                auth = auth
            )
            .to_string(),
        ),
        (Some(fhir_version), None) => {
            Some(t!("msg.fhir_advertised_version", fhir_version = fhir_version).to_string())
        }
        (None, Some(auth)) => Some(t!("msg.fhir_advertised_auth", auth = auth).to_string()),
        (None, None) => None,
    }
}

/// Translate one [`CapabilityWarning`] into its user-facing warning text.
fn warning_text(warning: CapabilityWarning) -> Option<String> {
    let text = match warning {
        CapabilityWarning::CapabilityMissing { status } => {
            t!("msg.fhir_warn_capability_missing", status = status).to_string()
        }
        CapabilityWarning::CapabilityMalformed => {
            t!("msg.fhir_warn_capability_malformed").to_string()
        }
        CapabilityWarning::SmartMissing { status } => {
            t!("msg.fhir_warn_smart_missing", status = status).to_string()
        }
        CapabilityWarning::SmartMalformed => t!("msg.fhir_warn_smart_malformed").to_string(),
        CapabilityWarning::UnsupportedInteraction {
            interaction,
            resource_type,
        } => t!(
            "msg.fhir_warn_unsupported_interaction",
            interaction = interaction.word(),
            resource_type = resource_type
        )
        .to_string(),
        CapabilityWarning::UnsupportedVersionedUpdate {
            resource_type,
            versioning: Some(policy),
        } => t!(
            "msg.fhir_warn_if_match_policy",
            resource_type = resource_type,
            policy = policy
        )
        .to_string(),
        CapabilityWarning::UnsupportedVersionedUpdate {
            resource_type,
            versioning: None,
        } => t!(
            "msg.fhir_warn_if_match_unadvertised",
            resource_type = resource_type
        )
        .to_string(),
        CapabilityWarning::UnsupportedAuthMethod {
            configured,
            advertised,
        } => t!(
            "msg.fhir_warn_unsupported_auth",
            configured = configured,
            advertised = advertised.join(", ")
        )
        .to_string(),
        _ => return None,
    };
    Some(text)
}
