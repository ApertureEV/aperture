//! The OpenAPI document (`docs/openapi.json`), generated from the route annotations.
//!
//! Regenerate with `cargo run --bin openapi > ../docs/openapi.json` (from `backend/`);
//! the `openapi_spec_is_current` test fails while the committed file is stale.

use utoipa::{
    Modify, OpenApi, ToSchema,
    openapi::{
        self, Components, RefOr, Required,
        path::{Operation, Parameter, ParameterBuilder, ParameterIn},
        response::{ResponseBuilder, Responses},
        security::{ApiKey, ApiKeyValue, SecurityRequirement, SecurityScheme},
    },
};

use crate::error::ErrorBody;

/// `Health.egress` (mirrors `crate::egress::EgressStatus`, which is integrity-locked;
/// `egress_status_schema_matches` keeps the two in step).
#[derive(ToSchema)]
#[schema(as = EgressStatus)]
#[allow(dead_code)]
pub struct EgressStatusSchema {
    /// Public hosts Aperture may currently contact.
    external: Vec<String>,
    /// Internal clients reach only private Docker-network addresses.
    internal_allowed: bool,
    /// Active internal purposes.
    internal: Vec<String>,
    /// `APERTURE_EGRESS_ALLOW_TAILNET`.
    tailnet: bool,
    /// The selected AI provider (`anthropic` | `openai` | `gemini` | `local`), if any.
    ai_provider: Option<String>,
    /// The selected AI provider's host (`local` for the internal provider).
    ai_host: Option<String>,
    /// False while Ultra Secure Mode has internet access off.
    internet_access: bool,
    /// True when `APERTURE_ULTRA_SECURE` forces the mode.
    ultra_secure_locked: bool,
    /// Build fingerprint of the egress policy.
    fingerprint: String,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Aperture API",
        version = "1",
        description = "The machine contract between Aperture's backend and web UI. Generated from the \
backend's route annotations (utoipa); docs/API.md is the human overview. All units metric; \
timestamps ISO-8601 UTC. Mutating requests need the `X-Aperture: 1` header (CSRF guard). \
In View-only mode every mutating route answers 403 `view_only` (or does not exist when \
APERTURE_VIEW_ONLY locks it).",
        license(name = "MIT")
    ),
    paths(super::command_doc::execute, super::command_doc::log),
    components(schemas(ErrorBody)),
    modifiers(&Contract),
    tags(
        (name = "system", description = "Health and map configuration"),
        (name = "auth", description = "Sign-in (password mode) and the current user"),
        (name = "settings", description = "App settings and Privacy & Security"),
        (name = "cars", description = "Cars, live state, departure planner, smart charging"),
        (name = "drives", description = "Drives"),
        (name = "drivers", description = "Driver profiles and clock-in/out assignments (groundwork)"),
        (name = "charges", description = "Charging sessions and costs"),
        (name = "dcfc", description = "DCFC Tracker price suggestions (optional integration)"),
        (name = "ai", description = "Ion (AI assistant), proposals, audit log and MCP clients"),
        (name = "geofences", description = "Geofences and time-of-use tariffs"),
        (name = "insights", description = "Insights pack: battery, efficiency, savings, trips"),
        (name = "vehicle", description = "Vehicle profile and recalls"),
        (name = "range", description = "\"Can I make it?\" range prediction and place search"),
        (name = "parking", description = "Parking history"),
        (name = "notifications", description = "Notifications (optional integration)"),
        (name = "connectivity", description = "Vehicle connectivity: TeslaMate, RivianMate (mirrored read-only) and planned providers"),
        (name = "tesla", description = "Tesla connection: billed sessions and FSD miles (optional)"),
        (name = "mirror", description = "TeslaMateApi mirror data source (APERTURE_SOURCE=teslamateapi)"),
        (name = "commands", description = "Car commands (car-control builds with APERTURE_CAR_CONTROL=on only)"),
        (name = "stream", description = "Live state over server-sent events"),
    )
)]
struct ApiDoc;

/// Combines the base document with the public and protected route documents.
pub fn document(public: openapi::OpenApi, protected: openapi::OpenApi) -> openapi::OpenApi {
    let mut doc = ApiDoc::openapi();
    // The public routes need no session; everything else does.
    let mut public = public;
    for item in public.paths.paths.values_mut() {
        for op in operations(item) {
            op.security = Some(vec![SecurityRequirement::default()]);
        }
    }
    doc.merge(public);
    doc.merge(protected);
    Contract.modify(&mut doc);
    doc
}

fn operations(item: &mut openapi::PathItem) -> impl Iterator<Item = &mut Operation> {
    [&mut item.get, &mut item.put, &mut item.post, &mut item.delete, &mut item.patch].into_iter().filter_map(Option::as_mut)
}

/// Adds what every operation shares: the error responses, the session/CSRF security
/// requirements and the `X-Aperture` header on mutating operations.
struct Contract;

impl Modify for Contract {
    fn modify(&self, doc: &mut openapi::OpenApi) {
        let components = doc.components.get_or_insert_with(Components::new);
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                crate::auth::COOKIE_NAME,
                "Password mode session cookie. SSO modes (Tailscale, Cloudflare Access, Pangolin, proxy header) \
authenticate at the proxy instead.",
            ))),
        );
        components.add_security_scheme(
            "csrf",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::with_description(
                "X-Aperture",
                "CSRF guard: every POST/PUT/PATCH/DELETE must send `X-Aperture: 1` (403 `csrf` otherwise).",
            ))),
        );
        for item in doc.paths.paths.values_mut() {
            for (method, op) in [
                ("get", &mut item.get),
                ("put", &mut item.put),
                ("post", &mut item.post),
                ("delete", &mut item.delete),
                ("patch", &mut item.patch),
            ] {
                let Some(op) = op.as_mut() else { continue };
                let public = op.security.as_ref().is_some_and(|s| s.iter().all(|r| *r == SecurityRequirement::default()));
                let write = method != "get";
                // Unique operation ids (`<tag>_<handler>`), e.g. `ai_get_settings`.
                if let (Some(tag), Some(id)) = (op.tags.as_ref().and_then(|t| t.first()), op.operation_id.as_ref())
                    && !id.starts_with(&format!("{tag}_"))
                {
                    op.operation_id = Some(format!("{tag}_{id}"));
                }
                if write {
                    let has = op.parameters.as_ref().is_some_and(|ps| ps.iter().any(|p| matches!(p, RefOr::T(p) if p.name == "X-Aperture")));
                    if !has {
                        op.parameters.get_or_insert_with(Vec::new).push(RefOr::T(csrf_header()));
                    }
                }
                if !public {
                    let mut reqs = vec![SecurityRequirement::new::<_, _, &str>("session", [])];
                    if write {
                        reqs = vec![
                            SecurityRequirement::new::<_, _, &str>("session", []).add::<_, _, &str>("csrf", []),
                        ];
                    }
                    op.security = Some(reqs);
                }
                add_errors(&mut op.responses, write, public);
            }
        }
    }
}

fn csrf_header() -> Parameter {
    ParameterBuilder::new()
        .name("X-Aperture")
        .parameter_in(ParameterIn::Header)
        .required(Required::True)
        .description(Some("CSRF guard; must be `1`."))
        .schema(Some(
            openapi::ObjectBuilder::new()
                .schema_type(openapi::schema::Type::String)
                .enum_values(Some(["1"])),
        ))
        .build()
}

fn error_response(description: &str) -> RefOr<openapi::Response> {
    ResponseBuilder::new()
        .description(description)
        .content("application/json", openapi::ContentBuilder::new().schema(Some(openapi::Ref::from_schema_name("ApiError"))).build())
        .build()
        .into()
}

fn add_errors(r: &mut Responses, write: bool, public: bool) {
    let mut add = |code: &str, d: &str| {
        r.responses.entry(code.to_string()).or_insert_with(|| error_response(d));
    };
    add("400", "`invalid_request`: the request does not match this contract (unknown field, out-of-range value, …)");
    if !public {
        add("401", "`unauthorized`: not signed in (body carries `auth_mode`)");
    }
    if write {
        add("403", "`csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on)");
        add("413", "`payload_too_large`: the body is over the limit (64 KiB)");
        add("415", "`unsupported_media_type`: a body that is not `application/json`");
    }
    add("429", "`rate_limited`: too many requests from this client (see `Retry-After`)");
    add("500", "`internal`: an internal error (details are only logged)");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mirror above and the real `EgressStatus` serialize the same keys.
    #[test]
    fn egress_status_schema_matches() {
        let st = crate::AppState::new(
            crate::config::Config::from_lookup(|k| (k == "APERTURE_AUTH").then(|| "none".to_string())).unwrap(),
            None,
            std::sync::Arc::new(crate::mqtt::LiveHub::new()),
            crate::settings::KvStore::memory_only(),
        );
        let real = serde_json::to_value(crate::egress::status(&st)).unwrap();
        let mut real: Vec<String> = real.as_object().unwrap().keys().cloned().collect();
        real.sort();
        let schema = serde_json::to_value(<EgressStatusSchema as utoipa::PartialSchema>::schema()).unwrap();
        let mut mirror: Vec<String> = schema["properties"].as_object().unwrap().keys().cloned().collect();
        mirror.sort();
        assert_eq!(real, mirror);
    }
}
