//! The blocking network layer (feature `net`): token fetch and request
//! execution over `vix-http-client`. Call from a background thread.
//!
//! Nothing here logs, caches or persists anything: a token lives only for the
//! duration of one [`execute`] call, and error values carry no URL or body.
//!
//! The functions take the environment as a lookup closure (`env`) rather than
//! reading `std::env` directly, which keeps credential resolution testable and
//! lets the host decide what is visible. Spec: `crates/vix-fhir/spec/index.md`.

use vix_http_client::{HttpError, Request, Response, rest, send_response, send_response_capped};

pub use vix_http_client::{BodyState, CappedResponse, Timeouts};

use crate::{
    Auth, BuiltRequest, CapabilityDoc, DiscoveredCapabilities, FhirError, Profile, Secret,
    SmartDoc, parse_capability_statement, parse_smart_configuration, parse_token_response,
};

/// The largest discovery document (`CapabilityStatement` or SMART
/// `.well-known/smart-configuration`) read before a write, in bytes (4 MiB,
/// T1075).
pub const MAX_DISCOVERY_BYTES: u64 = 4 * 1024 * 1024;

/// Fetch an access token with the client-credentials grant, when the profile
/// asks for one. `None` for the other authentication schemes.
///
/// # Errors
/// [`FhirError::EnvMissing`] for an unset credential variable,
/// [`FhirError::Transport`] when the token endpoint cannot be reached, and
/// [`FhirError::BadTokenResponse`] when its reply holds no token.
pub fn fetch_token(
    profile: &Profile,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Secret>, FhirError> {
    let Some(tr) = profile.token_request(env)? else {
        return Ok(None);
    };
    // Build the Basic header from the raw `id:secret` pair; `encode_basic_auth`
    // below base64-encodes it in place, so the plain pair never goes on the wire.
    let mut req = Request {
        method: "POST".to_string(),
        url: tr.url.clone(),
        headers: vec![
            (
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("Accept".to_string(), "application/json".to_string()),
            (
                "Authorization".to_string(),
                format!("Basic {}:{}", tr.client_id, tr.client_secret.expose()),
            ),
        ],
        body: tr.form_body(),
    };
    rest::encode_basic_auth(&mut req);
    let resp = send_response(&req).map_err(|_| FhirError::Transport)?;
    if !(200..300).contains(&resp.status) {
        return Err(FhirError::BadTokenResponse);
    }
    parse_token_response(&resp.body).map(Some)
}

/// Perform `built` against the profile's server, authenticating as the profile
/// says. An HTTP error *status* is returned as `Ok` (it carries an
/// `OperationOutcome` worth showing).
///
/// # Errors
/// Any error of [`fetch_token`] / [`Profile::bearer`],
/// [`FhirError::Transport`] when the server could not be reached (nothing
/// was sent), and [`FhirError::OutcomeUnknown`] when the request may have
/// reached it but no reply came back (T807).
pub fn execute(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Response, FhirError> {
    let req = authorized(profile, built, env)?;
    send_response(&req).map_err(|e| delivery_error(&e))
}

/// A wire failure as the FHIR error that says whether the request was sent
/// (T807): certainly not sent is [`FhirError::Transport`]; anything else
/// (the connection broke after it was made, a reply that never came) is
/// [`FhirError::OutcomeUnknown`], because a write may have been applied.
fn delivery_error(e: &HttpError) -> FhirError {
    if e.not_sent() {
        FhirError::Transport
    } else {
        FhirError::OutcomeUnknown
    }
}

/// [`execute`], reading at most `max_body` bytes of the reply and saying
/// whether the body is whole (T814): a reply that is too large, cut short or
/// not UTF-8 comes back as `Ok` with that [`vix_http_client::BodyState`], so
/// the host can show it as its own result instead of a parse failure. The App
/// passes [`crate::MAX_REPLY_BYTES`].
///
/// # Errors
/// As [`execute`].
pub fn execute_capped(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
    max_body: u64,
) -> Result<CappedResponse, FhirError> {
    execute_capped_with(profile, built, env, max_body, Timeouts::DEFAULT)
}

/// [`execute_capped`] with explicit `timeouts` (tests shorten the read
/// timeout to exercise a server that takes a request and never answers).
///
/// # Errors
/// As [`execute`].
pub fn execute_capped_with(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
    max_body: u64,
    timeouts: Timeouts,
) -> Result<CappedResponse, FhirError> {
    let req = authorized(profile, built, env)?;
    send_response_capped(&req, timeouts, max_body).map_err(|e| delivery_error(&e))
}

/// Fetch `GET [base]/metadata` (and `GET [base]/.well-known/smart-configuration`
/// when `profile.auth` is not [`Auth::None`]) using [`MAX_DISCOVERY_BYTES`] and
/// [`Timeouts::DEFAULT`] (T1075).
#[must_use]
pub fn discover_capabilities(
    profile: &Profile,
    env: &dyn Fn(&str) -> Option<String>,
) -> DiscoveredCapabilities {
    discover_capabilities_with(profile, env, MAX_DISCOVERY_BYTES, Timeouts::DEFAULT)
}

/// [`discover_capabilities`] with explicit byte cap and timeouts.
#[must_use]
pub fn discover_capabilities_with(
    profile: &Profile,
    env: &dyn Fn(&str) -> Option<String>,
    max_body: u64,
    timeouts: Timeouts,
) -> DiscoveredCapabilities {
    let capability = fetch_capability_doc(profile, env, max_body, timeouts);
    let smart = if matches!(profile.auth, Auth::None) {
        SmartDoc::Skipped
    } else {
        fetch_smart_doc(profile, max_body, timeouts)
    };
    DiscoveredCapabilities { capability, smart }
}

/// Fetch and classify `GET [base]/metadata`, retrying once with credentials on
/// `401` or `403` for authenticated profiles.
fn fetch_capability_doc(
    profile: &Profile,
    env: &dyn Fn(&str) -> Option<String>,
    max_body: u64,
    timeouts: Timeouts,
) -> CapabilityDoc {
    let built = BuiltRequest {
        method: "GET",
        url: format!("{}/metadata", profile.base_url),
        headers: vec![("Accept".to_string(), "application/fhir+json".to_string())],
        body: String::new(),
    };
    let req = Request {
        method: built.method.to_string(),
        url: built.url.clone(),
        headers: built.headers.clone(),
        body: String::new(),
    };
    let Ok(mut resp) = send_response_capped(&req, timeouts, max_body) else {
        return CapabilityDoc::Unreachable;
    };
    if matches!(resp.response.status, 401 | 403)
        && !matches!(profile.auth, Auth::None)
        && let Ok(authed) = execute_capped_with(profile, &built, env, max_body, timeouts)
    {
        resp = authed;
    }
    if resp.state != BodyState::Complete {
        return CapabilityDoc::Malformed;
    }
    if !(200..300).contains(&resp.response.status) {
        return CapabilityDoc::Missing {
            status: resp.response.status,
        };
    }
    match parse_capability_statement(&resp.response.body) {
        Ok(cs) => CapabilityDoc::Loaded(cs),
        Err(_) => CapabilityDoc::Malformed,
    }
}

/// Fetch and classify `GET [base]/.well-known/smart-configuration`.
fn fetch_smart_doc(profile: &Profile, max_body: u64, timeouts: Timeouts) -> SmartDoc {
    let req = Request {
        method: "GET".to_string(),
        url: format!("{}/.well-known/smart-configuration", profile.base_url),
        headers: vec![("Accept".to_string(), "application/json".to_string())],
        body: String::new(),
    };
    let Ok(resp) = send_response_capped(&req, timeouts, max_body) else {
        return SmartDoc::Unreachable;
    };
    if resp.state != BodyState::Complete {
        return SmartDoc::Malformed;
    }
    if !(200..300).contains(&resp.response.status) {
        return SmartDoc::Missing {
            status: resp.response.status,
        };
    }
    match parse_smart_configuration(&resp.response.body) {
        Ok(sc) => SmartDoc::Loaded(sc),
        Err(_) => SmartDoc::Malformed,
    }
}

/// `built` as a wire request, with the profile's credential attached.
fn authorized(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Request, FhirError> {
    // A statically configured bearer token wins; otherwise fall back to the
    // client-credentials grant (which is `None` for schemes needing no token).
    let token = match profile.bearer(env)? {
        Some(t) => Some(t),
        None => fetch_token(profile, env)?,
    };
    let mut headers = built
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>();
    // The token is appended last and only here, so it exists in memory just for
    // this one request.
    if let Some(t) = token {
        headers.push((
            "Authorization".to_string(),
            format!("Bearer {}", t.expose()),
        ));
    }
    Ok(Request {
        method: built.method.to_string(),
        url: built.url.clone(),
        headers,
        body: built.body.clone(),
    })
}
