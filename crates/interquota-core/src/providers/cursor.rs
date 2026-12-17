use std::path::Path;

use base64::Engine as _;

use super::chromium::{self, CookieKeys};
use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, first_number,
    get_request, jwt_claims, text, time_at,
};
use crate::model::{
    AccountStatus, Provider, UsageWindow, remaining_from_ratio, remaining_from_used,
};
use crate::ports::{ReadError, ReaderContext, request_json, required_json, token};

const SAFE_STORAGE: &str = "cursor-safe-storage:v1:";

const UNKNOWN_ACCOUNT: ReadError = ReadError::new(
    AccountStatus::InvalidData,
    "Couldn’t identify the account from the saved Cursor sign-in.",
);

/// Local Cursor browser-cookie session reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Cursor
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let file = required_json(
            context.files,
            &context.locations.config.join("cursor/auth.json"),
        );
        let ide_dir = if cfg!(target_os = "macos") {
            context
                .locations
                .home
                .join("Library/Application Support/Cursor")
        } else {
            context.locations.config.join("Cursor")
        };
        let ide = context
            .files
            .read_cursor_auth(&ide_dir.join("User/globalStorage/state.vscdb"))
            .and_then(|auth| auth.map(|auth| reveal(auth, context, &ide_dir)).transpose());
        let mut sessions = Vec::new();
        match file {
            Ok(auth) => sessions.push(session(&auth, context)),
            Err(error) if error.status != AccountStatus::Missing => sessions.push(Err(error)),
            Err(_) => {}
        }
        match ide {
            Ok(Some(auth)) => sessions.push(session(&auth, context)),
            Err(error) => sessions.push(Err(error)),
            Ok(None) => {}
        }
        sessions.sort_by_key(Result::is_err);
        Ok(sessions)
    }
}

/// Cursor encrypts its IDE tokens at rest with Electron `safeStorage`.
fn reveal(
    mut auth: serde_json::Value,
    context: &ReaderContext<'_>,
    directory: &Path,
) -> Result<serde_json::Value, ReadError> {
    let Some(sealed) = auth
        .get("accessToken")
        .and_then(serde_json::Value::as_str)
        .and_then(|token| token.strip_prefix(SAFE_STORAGE))
    else {
        return Ok(auth);
    };
    let sealed = base64::engine::general_purpose::STANDARD
        .decode(sealed.trim())
        .map_err(|_| {
            ReadError::new(
                AccountStatus::InvalidData,
                "Cursor sign-in has an unreadable encrypted token",
            )
        })?;
    let keys = CookieKeys::load(context, "Cursor", directory)?;
    auth["accessToken"] = serde_json::Value::String(chromium::decrypt_text(&sealed, &keys)?);
    Ok(auth)
}

fn session<'a>(
    auth: &serde_json::Value,
    context: &'a ReaderContext<'a>,
) -> Result<LocalSession<'a>, ReadError> {
    let access = token(auth.get("accessToken").or_else(|| auth.get("access_token")))?;
    let user = subject(&access).ok_or(UNKNOWN_ACCOUNT)?;
    let label = super::text(auth, &["email"])
        .or_else(|| jwt_claims(&access).and_then(|claims| super::text(&claims, &["email"])))
        .unwrap_or_else(|| format!("Cursor {}", super::short_scope(&user)));
    let id = super::account_id(&[&user]);
    let session = LocalSession::new(
        id,
        label,
        async move { fetch_usage(context, &access).await },
    );
    Ok(session)
}

/// Reads Cursor usage with the `WorkOS` session identity.
pub async fn fetch_usage(
    context: &ReaderContext<'_>,
    access: &str,
) -> Result<ProviderUsage, ReadError> {
    let user = subject(access).ok_or(UNKNOWN_ACCOUNT)?;
    let cookie = format!("WorkosCursorSessionToken={user}%3A%3A{access}");
    let body = request_json(
        context.http,
        get_request(
            "https://cursor.com/api/usage-summary",
            vec![
                ("cookie", cookie),
                ("accept", "application/json".to_owned()),
            ],
        ),
    )
    .await?;
    let plan = at(&body, &["individualUsage", "plan"])
        .or_else(|| at(&body, &["individual_usage", "plan"]))
        .or_else(|| body.get("planUsage"))
        .or_else(|| body.get("plan_usage"));
    let reset =
        time_at(&body, &["billingCycleEnd"]).or_else(|| time_at(&body, &["billing_cycle_end"]));
    let percent = |names: &[&[&str]]| {
        plan.and_then(|plan| first_number(plan, names))
            .and_then(remaining_from_used)
    };
    let mut windows = vec![UsageWindow::new(
        "Plan",
        percent(&[&["totalPercentUsed"], &["total_percent_used"]]),
        reset,
    )];
    // Auto and API pools are only reported on plans that split usage.
    for (label, names) in [
        ("Auto", [&["autoPercentUsed"][..], &["auto_percent_used"]]),
        ("API", [&["apiPercentUsed"][..], &["api_percent_used"]]),
    ] {
        if plan.and_then(|plan| first_number(plan, &names)).is_some() {
            windows.push(UsageWindow::new(label, percent(&names), reset));
        }
    }
    if let Some(on_demand) = on_demand(&body) {
        windows.push(UsageWindow::new("On-demand", Some(on_demand), reset));
    }
    let plan = fetch_membership(context, access).await;
    Ok(ProviderUsage::new(None, windows).with_plan(plan))
}

async fn fetch_membership(context: &ReaderContext<'_>, access: &str) -> Option<String> {
    for (profile, url) in [
        ("full", "https://api2.cursor.sh/auth/full_stripe_profile"),
        ("basic", "https://api2.cursor.sh/auth/stripe_profile"),
    ] {
        let request = get_request(
            url,
            vec![bearer(access), ("accept", "application/json".to_owned())],
        );
        match request_json(context.http, request).await {
            Ok(body) => {
                if let Some(plan) = membership(&body) {
                    return Some(plan);
                }
            }
            Err(error) => log::debug!("Cursor {profile} billing profile unavailable: {error}"),
        }
    }
    log::warn!("Cursor billing profile did not provide a plan; keeping quota data");
    None
}

fn membership(body: &serde_json::Value) -> Option<String> {
    let membership = text(body, &["membershipType"]);
    let individual = text(body, &["individualMembershipType"]);
    let plan = if individual
        .as_deref()
        .is_some_and(|plan| !plan.eq_ignore_ascii_case("free"))
        && !membership
            .as_deref()
            .is_some_and(|plan| plan.eq_ignore_ascii_case("enterprise"))
    {
        individual
    } else {
        membership.or(individual)
    };
    plan.map(|plan| cursor_plan_name(&plan).unwrap_or(&plan).to_owned())
        .or_else(|| body.as_str().and_then(cursor_plan_name).map(str::to_owned))
}

fn cursor_plan_name(plan: &str) -> Option<&'static str> {
    match plan.trim().to_ascii_lowercase().as_str() {
        "enterprise" => Some("Enterprise"),
        "ultra" => Some("Ultra"),
        "pro_plus" | "pro+" => Some("Pro+"),
        "pro" | "individual" => Some("Pro"),
        "team" | "teams" | "business" => Some("Team"),
        "free" => Some("Free"),
        _ => None,
    }
}

/// What is left of the on-demand spending limit, when one is set.
fn on_demand(body: &serde_json::Value) -> Option<u8> {
    let spend = body
        .get("spendLimitUsage")
        .or_else(|| body.get("spend_limit_usage"))?;
    let limit = first_number(
        spend,
        &[
            &["individualLimit"],
            &["pooledLimit"],
            &["individual_limit"],
            &["pooled_limit"],
        ],
    )
    .filter(|limit| *limit > 0.0)?;
    let left = first_number(
        spend,
        &[
            &["individualRemaining"],
            &["pooledRemaining"],
            &["individual_remaining"],
            &["pooled_remaining"],
        ],
    )?;
    remaining_from_ratio(1.0 - left / limit)
}

/// Extracts the `WorkOS` account ID used in the Cursor session cookie.
pub fn subject(access: &str) -> Option<String> {
    let claim = jwt_claims(access)?;
    let subject = super::text(&claim, &["sub"])?;
    let user = subject.rsplit('|').next()?;
    user.starts_with("user_").then(|| user.to_owned())
}
