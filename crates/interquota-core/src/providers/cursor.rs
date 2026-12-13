use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, first_number, get_request,
    jwt_claims, time_at,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, request_json, required_json, token};

const UNKNOWN_ACCOUNT: ReadError = ReadError::new(
    AccountStatus::InvalidData,
    "Couldn’t identify the account from the saved Cursor sign-in.",
);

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
        let ide_path = if cfg!(target_os = "macos") {
            context
                .locations
                .home
                .join("Library/Application Support/Cursor/User/globalStorage/state.vscdb")
        } else {
            context
                .locations
                .config
                .join("Cursor/User/globalStorage/state.vscdb")
        };
        let ide = context.files.read_cursor_auth(&ide_path);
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
    let remaining = plan
        .and_then(|plan| first_number(plan, &[&["totalPercentUsed"], &["total_percent_used"]]))
        .and_then(remaining_from_used);
    let reset =
        time_at(&body, &["billingCycleEnd"]).or_else(|| time_at(&body, &["billing_cycle_end"]));
    Ok(ProviderUsage::new(
        None,
        vec![UsageWindow::new("Plan", remaining, reset)],
    ))
}

/// Extracts the `WorkOS` account ID used in the Cursor session cookie.
pub fn subject(access: &str) -> Option<String> {
    let claim = jwt_claims(access)?;
    let subject = super::text(&claim, &["sub"])?;
    let user = subject.rsplit('|').next()?;
    user.starts_with("user_").then(|| user.to_owned())
}
