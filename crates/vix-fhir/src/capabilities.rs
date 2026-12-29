//! Server `CapabilityStatement` and SMART configuration discovery (T1075).
//!
//! Before opening a write confirmation, the App inspects what a FHIR server
//! advertises at `GET [base]/metadata` (and, for authenticated profiles,
//! `GET [base]/.well-known/smart-configuration`). Parsing and compatibility
//! checks are pure and unit-tested here; the `net` module performs the bounded
//! HTTP fetches. Spec: `crates/vix-fhir/spec/index.md`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{Auth, FhirError, Interaction, Profile};

/// Interactions and versioning policy advertised for one FHIR resource type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceCapability {
    /// The FHIR resource type name (for example `"Patient"`).
    pub resource_type: String,
    /// Interaction codes advertised for this resource (`"read"`, `"create"`,
    /// `"update"`, `"delete"`, `"search-type"`, ...), deduplicated in order.
    pub interactions: Vec<String>,
    /// The advertised `versioning` policy (`"no-version"`, `"versioned"`,
    /// `"versioned-update"`), when stated.
    pub versioning: Option<String>,
}

/// Subset of a FHIR `CapabilityStatement` relevant to client writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityStatement {
    /// Advertised `fhirVersion` (for example `"4.0.1"`), when stated.
    pub fhir_version: Option<String>,
    /// Security service codes or texts from server `rest[].security.service`,
    /// deduplicated in order (for example `"SMART-on-FHIR"`, `"OAuth"`).
    pub security_services: Vec<String>,
    /// Per-resource capabilities collected from `rest[]` blocks with
    /// `mode == "server"`.
    pub resources: BTreeMap<String, ResourceCapability>,
}

/// Subset of a SMART `.well-known/smart-configuration` document relevant to
/// client authentication checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartConfiguration {
    /// Advertised OpenID/SMART `issuer`, when stated.
    pub issuer: Option<String>,
    /// Advertised `authorization_endpoint`, when stated.
    pub authorization_endpoint: Option<String>,
    /// Advertised `token_endpoint`, when stated.
    pub token_endpoint: Option<String>,
    /// Supported client authentication methods at the token endpoint (for
    /// example `"client_secret_basic"`, `"private_key_jwt"`).
    pub token_endpoint_auth_methods_supported: Vec<String>,
    /// Supported OAuth 2.0 grant types.
    pub grant_types_supported: Vec<String>,
    /// Advertised SMART capability strings.
    pub capabilities: Vec<String>,
}

/// Result of attempting to fetch and parse `GET [base]/metadata`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityDoc {
    /// A valid `CapabilityStatement` was parsed.
    Loaded(CapabilityStatement),
    /// The server replied with a non-2xx HTTP status.
    Missing {
        /// The HTTP status code returned for `GET [base]/metadata`.
        status: u16,
    },
    /// The reply body was unreadable, truncated, too large, not JSON, or not a
    /// `CapabilityStatement`.
    Malformed,
    /// The server could not be reached or did not finish replying.
    Unreachable,
}

/// Result of attempting to fetch and parse
/// `GET [base]/.well-known/smart-configuration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SmartDoc {
    /// Discovery was not requested (unauthenticated profile or explicit
    /// `capabilities` command).
    Skipped,
    /// A valid SMART configuration document was parsed.
    Loaded(SmartConfiguration),
    /// The server replied with a non-2xx HTTP status.
    Missing {
        /// The HTTP status code returned for SMART discovery.
        status: u16,
    },
    /// The reply body was unreadable, truncated, too large, not JSON, or did
    /// not match the SMART configuration shape.
    Malformed,
    /// The server could not be reached or did not finish replying.
    Unreachable,
}

/// A pre-write compatibility or discovery warning derived from
/// [`DiscoveredCapabilities`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CapabilityWarning {
    /// `GET [base]/metadata` returned a non-2xx HTTP status.
    CapabilityMissing {
        /// The HTTP status returned by the server.
        status: u16,
    },
    /// `GET [base]/metadata` did not yield a valid `CapabilityStatement`.
    CapabilityMalformed,
    /// The server advertised `SMART-on-FHIR` security, but SMART discovery
    /// returned a non-2xx HTTP status.
    SmartMissing {
        /// The HTTP status returned by the server.
        status: u16,
    },
    /// SMART discovery did not yield a valid `.well-known/smart-configuration`
    /// document.
    SmartMalformed,
    /// The requested write interaction is not advertised for the resource type.
    UnsupportedInteraction {
        /// The interaction the user is about to send.
        interaction: Interaction,
        /// The target FHIR resource type.
        resource_type: String,
    },
    /// An `If-Match` update targets a resource whose advertised `versioning`
    /// is not `"versioned-update"`.
    UnsupportedVersionedUpdate {
        /// The target FHIR resource type.
        resource_type: String,
        /// The advertised `versioning` policy, if any.
        versioning: Option<String>,
    },
    /// The profile's token authentication method is not in
    /// `token_endpoint_auth_methods_supported`.
    UnsupportedAuthMethod {
        /// The method the client profile uses (for example
        /// `"client_secret_basic"`).
        configured: &'static str,
        /// The non-empty list advertised by the server.
        advertised: Vec<String>,
    },
}

/// Combined `CapabilityStatement` and SMART discovery state for one profile,
/// held in memory only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredCapabilities {
    /// Result of fetching `GET [base]/metadata`.
    pub capability: CapabilityDoc,
    /// Result of fetching `GET [base]/.well-known/smart-configuration`.
    pub smart: SmartDoc,
}

/// Push `item` into `out` if it is not already present.
fn push_unique(out: &mut Vec<String>, item: String) {
    if !out.iter().any(|existing| existing == &item) {
        out.push(item);
    }
}

/// Return `v` trimmed when it is a non-empty JSON string.
fn non_empty_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Parse an optional string field of a SMART configuration object; reject a
/// present non-null non-string value.
fn opt_smart_string(value: &Value, field: &str) -> Result<Option<String>, FhirError> {
    let Some(raw) = value.get(field) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    raw.as_str()
        .map(|s| {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
        .ok_or(FhirError::BadSmartConfiguration)
}

/// Parse an optional string-array field of a SMART configuration object;
/// reject a present non-null value that is not an array of strings.
fn opt_smart_string_list(value: &Value, field: &str) -> Result<Vec<String>, FhirError> {
    let Some(raw) = value.get(field) else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let Some(items) = raw.as_array() else {
        return Err(FhirError::BadSmartConfiguration);
    };
    let mut out = Vec::new();
    for item in items {
        let Some(s) = item.as_str() else {
            return Err(FhirError::BadSmartConfiguration);
        };
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            push_unique(&mut out, trimmed.to_string());
        }
    }
    Ok(out)
}

impl CapabilityStatement {
    /// Whether the server advertises support for `interaction` on
    /// `resource_type`.
    #[must_use]
    pub fn supports_interaction(&self, interaction: Interaction, resource_type: &str) -> bool {
        if interaction == Interaction::Capabilities {
            return true;
        }
        let Some(res) = self.resources.get(resource_type) else {
            return false;
        };
        let has = |code: &str| res.interactions.iter().any(|c| c == code);
        match interaction {
            Interaction::Capabilities => true,
            Interaction::Read => has("read"),
            Interaction::Search => has("search-type"),
            Interaction::Create => has("create"),
            Interaction::Update => has("update"),
            Interaction::Delete => has("delete"),
            Interaction::History => has("history-instance") || has("history-type"),
        }
    }

    /// The advertised `versioning` policy for `resource_type`, when stated.
    #[must_use]
    pub fn resource_versioning(&self, resource_type: &str) -> Option<&str> {
        self.resources
            .get(resource_type)
            .and_then(|r| r.versioning.as_deref())
    }

    /// Whether the server advertises `versioning == "versioned-update"` for
    /// `resource_type`.
    #[must_use]
    pub fn supports_versioned_update(&self, resource_type: &str) -> bool {
        self.resource_versioning(resource_type) == Some("versioned-update")
    }

    /// Whether the server lists `SMART-on-FHIR` under `rest[].security.service`.
    #[must_use]
    pub fn advertises_smart(&self) -> bool {
        self.security_services
            .iter()
            .any(|s| s.eq_ignore_ascii_case("SMART-on-FHIR"))
    }
}

/// Parse a FHIR `CapabilityStatement` JSON document.
///
/// # Errors
/// [`FhirError::Incomplete`] when the JSON stops before its end,
/// [`FhirError::NotJson`] when `text` is not JSON, [`FhirError::NotFhir`] when
/// it is not a FHIR resource object, and [`FhirError::NotCapabilityStatement`]
/// when its `resourceType` is something else.
pub fn parse_capability_statement(text: &str) -> Result<CapabilityStatement, FhirError> {
    let top = crate::top_members(text)?;
    let rtype = top
        .get("resourceType")
        .and_then(|r| serde_json::from_str::<String>(r.get()).ok());
    match rtype.as_deref() {
        Some("CapabilityStatement") => {}
        Some(_) => return Err(FhirError::NotCapabilityStatement),
        None => return Err(FhirError::NotFhir),
    }
    let value: Value = serde_json::from_str(text).map_err(|_| FhirError::NotFhir)?;
    let fhir_version = non_empty_str(value.get("fhirVersion"));
    let mut security_services = Vec::new();
    let mut resources: BTreeMap<String, ResourceCapability> = BTreeMap::new();

    if let Some(rest_items) = value.get("rest").and_then(Value::as_array) {
        for rest in rest_items {
            if rest.get("mode").and_then(Value::as_str) != Some("server") {
                continue;
            }
            if let Some(services) = rest
                .get("security")
                .and_then(|s| s.get("service"))
                .and_then(Value::as_array)
            {
                for concept in services {
                    let mut found = false;
                    if let Some(codings) = concept.get("coding").and_then(Value::as_array) {
                        for coding in codings {
                            if let Some(code) = non_empty_str(coding.get("code")) {
                                push_unique(&mut security_services, code);
                                found = true;
                            }
                        }
                    }
                    if !found && let Some(text) = non_empty_str(concept.get("text")) {
                        push_unique(&mut security_services, text);
                    }
                }
            }
            if let Some(res_items) = rest.get("resource").and_then(Value::as_array) {
                for res in res_items {
                    let Some(resource_type) = non_empty_str(res.get("type")) else {
                        continue;
                    };
                    let entry = resources.entry(resource_type.clone()).or_insert_with(|| {
                        ResourceCapability {
                            resource_type,
                            interactions: Vec::new(),
                            versioning: None,
                        }
                    });
                    if let Some(interactions) = res.get("interaction").and_then(Value::as_array) {
                        for inter in interactions {
                            if let Some(code) = non_empty_str(inter.get("code")) {
                                push_unique(&mut entry.interactions, code);
                            }
                        }
                    }
                    if let Some(versioning) = non_empty_str(res.get("versioning")) {
                        entry.versioning = Some(versioning);
                    }
                }
            }
        }
    }

    Ok(CapabilityStatement {
        fhir_version,
        security_services,
        resources,
    })
}

/// Parse a SMART `.well-known/smart-configuration` JSON document.
///
/// # Errors
/// [`FhirError::Incomplete`] when the JSON stops before its end,
/// [`FhirError::NotJson`] when `text` is not JSON, [`FhirError::NotFhir`] when
/// it is not a JSON object, and [`FhirError::BadSmartConfiguration`] when any
/// recognized field has the wrong shape or none of the recognized SMART
/// discovery fields are present and non-empty.
pub fn parse_smart_configuration(text: &str) -> Result<SmartConfiguration, FhirError> {
    let _top = crate::top_members(text)?;
    let value: Value = serde_json::from_str(text).map_err(|_| FhirError::NotFhir)?;
    let issuer = opt_smart_string(&value, "issuer")?;
    let authorization_endpoint = opt_smart_string(&value, "authorization_endpoint")?;
    let token_endpoint = opt_smart_string(&value, "token_endpoint")?;
    let token_endpoint_auth_methods_supported =
        opt_smart_string_list(&value, "token_endpoint_auth_methods_supported")?;
    let grant_types_supported = opt_smart_string_list(&value, "grant_types_supported")?;
    let capabilities = opt_smart_string_list(&value, "capabilities")?;

    let has_recognized = token_endpoint.is_some()
        || authorization_endpoint.is_some()
        || !token_endpoint_auth_methods_supported.is_empty()
        || !grant_types_supported.is_empty()
        || !capabilities.is_empty();
    if !has_recognized {
        return Err(FhirError::BadSmartConfiguration);
    }

    Ok(SmartConfiguration {
        issuer,
        authorization_endpoint,
        token_endpoint,
        token_endpoint_auth_methods_supported,
        grant_types_supported,
        capabilities,
    })
}

impl DiscoveredCapabilities {
    /// Whether this discovery result is worth caching in memory. Unreachable
    /// capability checks are retried on the next write attempt.
    #[must_use]
    pub fn is_cacheable(&self) -> bool {
        !matches!(self.capability, CapabilityDoc::Unreachable)
    }

    /// Whether this cached entry covers `profile` (an authenticated profile
    /// requires SMART discovery to have been attempted rather than skipped).
    #[must_use]
    pub fn covers_profile(&self, profile: &Profile) -> bool {
        matches!(profile.auth, Auth::None) || !matches!(self.smart, SmartDoc::Skipped)
    }

    /// The advertised `fhirVersion`, when a valid `CapabilityStatement` was
    /// loaded.
    #[must_use]
    pub fn fhir_version(&self) -> Option<&str> {
        match &self.capability {
            CapabilityDoc::Loaded(cs) => cs.fhir_version.as_deref(),
            CapabilityDoc::Missing { .. }
            | CapabilityDoc::Malformed
            | CapabilityDoc::Unreachable => None,
        }
    }

    /// A display summary of advertised authentication methods, preferring
    /// SMART `token_endpoint_auth_methods_supported`, then `CapabilityStatement`
    /// `rest[].security.service`.
    #[must_use]
    pub fn advertised_auth_methods(&self) -> Option<String> {
        if let SmartDoc::Loaded(sc) = &self.smart
            && !sc.token_endpoint_auth_methods_supported.is_empty()
        {
            return Some(sc.token_endpoint_auth_methods_supported.join(", "));
        }
        if let CapabilityDoc::Loaded(cs) = &self.capability
            && !cs.security_services.is_empty()
        {
            return Some(cs.security_services.join(", "));
        }
        if matches!(self.smart, SmartDoc::Loaded(_)) {
            return Some("SMART".to_string());
        }
        None
    }

    /// Check a write interaction against the discovered `CapabilityStatement`
    /// and SMART configuration, returning any warnings to show before sending.
    #[must_use]
    pub fn check_write(
        &self,
        profile: &Profile,
        interaction: Interaction,
        resource_type: &str,
        if_match: Option<&str>,
    ) -> Vec<CapabilityWarning> {
        let mut warnings = Vec::new();
        match &self.capability {
            CapabilityDoc::Loaded(cs) => {
                if interaction.is_write() && !cs.supports_interaction(interaction, resource_type) {
                    warnings.push(CapabilityWarning::UnsupportedInteraction {
                        interaction,
                        resource_type: resource_type.to_string(),
                    });
                }
                if interaction == Interaction::Update
                    && if_match.is_some()
                    && !cs.supports_versioned_update(resource_type)
                {
                    warnings.push(CapabilityWarning::UnsupportedVersionedUpdate {
                        resource_type: resource_type.to_string(),
                        versioning: cs.resource_versioning(resource_type).map(String::from),
                    });
                }
            }
            CapabilityDoc::Missing { status } => {
                warnings.push(CapabilityWarning::CapabilityMissing { status: *status });
            }
            CapabilityDoc::Malformed => {
                warnings.push(CapabilityWarning::CapabilityMalformed);
            }
            CapabilityDoc::Unreachable => {}
        }
        if !matches!(profile.auth, Auth::None) {
            match &self.smart {
                SmartDoc::Loaded(sc) => {
                    if matches!(profile.auth, Auth::SmartBackend { .. })
                        && !sc.token_endpoint_auth_methods_supported.is_empty()
                        && !sc
                            .token_endpoint_auth_methods_supported
                            .iter()
                            .any(|m| m == "client_secret_basic")
                    {
                        warnings.push(CapabilityWarning::UnsupportedAuthMethod {
                            configured: "client_secret_basic",
                            advertised: sc.token_endpoint_auth_methods_supported.clone(),
                        });
                    }
                }
                SmartDoc::Malformed => {
                    warnings.push(CapabilityWarning::SmartMalformed);
                }
                SmartDoc::Missing { status } => {
                    if matches!(&self.capability, CapabilityDoc::Loaded(cs) if cs.advertises_smart())
                    {
                        warnings.push(CapabilityWarning::SmartMissing { status: *status });
                    }
                }
                SmartDoc::Skipped | SmartDoc::Unreachable => {}
            }
        }
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAP_JSON: &str = r#"{
        "resourceType": "CapabilityStatement",
        "fhirVersion": "4.0.1",
        "rest": [
            {
                "mode": "client",
                "resource": [{"type": "Ignored", "interaction": [{"code": "create"}]}]
            },
            {
                "mode": "server",
                "security": {
                    "service": [
                        {"coding": [{"code": "SMART-on-FHIR"}, {"code": "SMART-on-FHIR"}]},
                        {"text": "OAuth"}
                    ]
                },
                "resource": [
                    {
                        "type": "Patient",
                        "versioning": "versioned-update",
                        "interaction": [
                            {"code": "read"},
                            {"code": "read"},
                            {"code": "create"},
                            {"code": "update"},
                            {"code": "history-instance"}
                        ]
                    },
                    {
                        "type": "Observation",
                        "versioning": "no-version",
                        "interaction": [{"code": "read"}, {"code": "update"}]
                    }
                ]
            }
        ]
    }"#;

    #[test]
    fn parses_capability_statement_and_checks_interactions() {
        let cs = parse_capability_statement(CAP_JSON).unwrap();
        assert_eq!(cs.fhir_version.as_deref(), Some("4.0.1"));
        assert_eq!(cs.security_services, vec!["SMART-on-FHIR", "OAuth"]);
        assert!(cs.advertises_smart());
        assert!(cs.supports_interaction(Interaction::Capabilities, ""));
        assert!(cs.supports_interaction(Interaction::Read, "Patient"));
        assert!(cs.supports_interaction(Interaction::Create, "Patient"));
        assert!(cs.supports_interaction(Interaction::Update, "Patient"));
        assert!(cs.supports_interaction(Interaction::History, "Patient"));
        assert!(!cs.supports_interaction(Interaction::Delete, "Patient"));
        assert!(!cs.supports_interaction(Interaction::Search, "Patient"));
        assert!(!cs.supports_interaction(Interaction::Create, "Ignored"));
        assert!(cs.supports_versioned_update("Patient"));
        assert!(!cs.supports_versioned_update("Observation"));
        assert_eq!(cs.resource_versioning("Observation"), Some("no-version"));
        assert_eq!(cs.resource_versioning("Missing"), None);
    }

    #[test]
    fn rejects_invalid_capability_documents() {
        assert_eq!(parse_capability_statement(""), Err(FhirError::Incomplete));
        assert_eq!(parse_capability_statement("{"), Err(FhirError::Incomplete));
        assert_eq!(
            parse_capability_statement("not json"),
            Err(FhirError::NotJson)
        );
        assert_eq!(parse_capability_statement("[]"), Err(FhirError::NotFhir));
        assert_eq!(parse_capability_statement("{}"), Err(FhirError::NotFhir));
        assert_eq!(
            parse_capability_statement(r#"{"resourceType":"Patient"}"#),
            Err(FhirError::NotCapabilityStatement)
        );
    }

    #[test]
    fn parses_and_validates_smart_configuration() {
        let raw = r#"{
            "issuer": "https://auth.example/fhir",
            "authorization_endpoint": "https://auth.example/authorize",
            "token_endpoint": "https://auth.example/token",
            "token_endpoint_auth_methods_supported": ["client_secret_basic", "private_key_jwt", "private_key_jwt"],
            "grant_types_supported": ["client_credentials"],
            "capabilities": ["client-confidential-symmetric"]
        }"#;
        let sc = parse_smart_configuration(raw).unwrap();
        assert_eq!(sc.issuer.as_deref(), Some("https://auth.example/fhir"));
        assert_eq!(
            sc.token_endpoint.as_deref(),
            Some("https://auth.example/token")
        );
        assert_eq!(
            sc.token_endpoint_auth_methods_supported,
            vec!["client_secret_basic", "private_key_jwt"]
        );
        assert_eq!(sc.grant_types_supported, vec!["client_credentials"]);
        assert_eq!(sc.capabilities, vec!["client-confidential-symmetric"]);

        assert_eq!(parse_smart_configuration(""), Err(FhirError::Incomplete));
        assert_eq!(parse_smart_configuration("nope"), Err(FhirError::NotJson));
        assert_eq!(parse_smart_configuration("[]"), Err(FhirError::NotFhir));
        for bad in [
            "{}",
            r#"{"error":"not_found"}"#,
            r#"{"token_endpoint":123}"#,
            r#"{"token_endpoint_auth_methods_supported":"client_secret_basic"}"#,
            r#"{"token_endpoint_auth_methods_supported":[1]}"#,
        ] {
            assert_eq!(
                parse_smart_configuration(bad),
                Err(FhirError::BadSmartConfiguration),
                "{bad}"
            );
        }
    }

    #[test]
    fn check_write_reports_unsupported_missing_malformed_and_auth_mismatch() {
        let cs = parse_capability_statement(CAP_JSON).unwrap();
        let oauth_profile = Profile::parse(
            r#"{"base_url":"https://f.example/r4","auth":{"type":"oauth_client_secret","token_url":"https://auth.example/token","client_id_env":"FHIR_ID","client_secret_env":"FHIR_SECRET"}}"#,
        )
        .unwrap();
        let open_profile = Profile::parse(r#"{"base_url":"https://f.example/r4"}"#).unwrap();

        let disc = DiscoveredCapabilities {
            capability: CapabilityDoc::Loaded(cs.clone()),
            smart: SmartDoc::Loaded(
                parse_smart_configuration(
                    r#"{"token_endpoint_auth_methods_supported":["private_key_jwt"]}"#,
                )
                .unwrap(),
            ),
        };
        assert!(disc.is_cacheable());
        assert!(disc.covers_profile(&oauth_profile));
        assert_eq!(disc.fhir_version(), Some("4.0.1"));
        assert_eq!(
            disc.advertised_auth_methods().as_deref(),
            Some("private_key_jwt")
        );

        let warnings = disc.check_write(
            &oauth_profile,
            Interaction::Update,
            "Observation",
            Some("W/\"1\""),
        );
        assert_eq!(
            warnings,
            vec![
                CapabilityWarning::UnsupportedVersionedUpdate {
                    resource_type: "Observation".into(),
                    versioning: Some("no-version".into()),
                },
                CapabilityWarning::UnsupportedAuthMethod {
                    configured: "client_secret_basic",
                    advertised: vec!["private_key_jwt".into()],
                },
            ]
        );

        let unsupported = disc.check_write(&open_profile, Interaction::Delete, "Patient", None);
        assert_eq!(
            unsupported,
            vec![CapabilityWarning::UnsupportedInteraction {
                interaction: Interaction::Delete,
                resource_type: "Patient".into(),
            }]
        );

        let missing = DiscoveredCapabilities {
            capability: CapabilityDoc::Missing { status: 404 },
            smart: SmartDoc::Skipped,
        };
        assert!(!missing.covers_profile(&oauth_profile));
        assert!(missing.covers_profile(&open_profile));
        assert_eq!(
            missing.check_write(&open_profile, Interaction::Create, "Patient", None),
            vec![CapabilityWarning::CapabilityMissing { status: 404 }]
        );

        let malformed = DiscoveredCapabilities {
            capability: CapabilityDoc::Malformed,
            smart: SmartDoc::Malformed,
        };
        assert_eq!(
            malformed.check_write(&oauth_profile, Interaction::Create, "Patient", None),
            vec![
                CapabilityWarning::CapabilityMalformed,
                CapabilityWarning::SmartMalformed,
            ]
        );

        let smart_missing = DiscoveredCapabilities {
            capability: CapabilityDoc::Loaded(cs),
            smart: SmartDoc::Missing { status: 404 },
        };
        assert_eq!(
            smart_missing.check_write(&oauth_profile, Interaction::Create, "Patient", None),
            vec![CapabilityWarning::SmartMissing { status: 404 }]
        );
        assert_eq!(
            smart_missing.advertised_auth_methods().as_deref(),
            Some("SMART-on-FHIR, OAuth")
        );

        let unreachable = DiscoveredCapabilities {
            capability: CapabilityDoc::Unreachable,
            smart: SmartDoc::Unreachable,
        };
        assert!(!unreachable.is_cacheable());
        assert_eq!(
            unreachable.check_write(&oauth_profile, Interaction::Create, "Patient", None),
            Vec::<CapabilityWarning>::new()
        );
    }
}
