use super::{LocalProvider, ProviderUsage, at, bearer, get_request, number, text, timestamp};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, ReaderFuture, request_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let path = context.locations.home.join(".claude/.credentials.json");
            let auth = match context.files.read(&path)? {
                Some(bytes) => {
                    let parsed = parse_credentials(&bytes);
                    #[cfg(target_os = "macos")]
                    let parsed = match parsed {
                        Ok(auth) => Ok(auth),
                        Err(error) => {
                            match context.external.lookup("Claude Code-credentials", "")? {
                                Some(bytes) => parse_credentials(&bytes),
                                None => Err(error),
                            }
                        }
                    };
                    parsed?
                }
                None => {
                    #[cfg(target_os = "macos")]
                    {
                        let bytes = context
                            .external
                            .lookup("Claude Code-credentials", "")?
                            .ok_or(ReadError::new(
                                AccountStatus::Missing,
                                "Claude login is absent",
                            ))?;
                        parse_credentials(&bytes)?
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        return Err(ReadError::new(
                            AccountStatus::Missing,
                            "Claude login is absent",
                        ));
                    }
                }
            };
            let oauth = at(&auth, &["claudeAiOauth"]).ok_or(ReadError::new(
                AccountStatus::InvalidData,
                "Claude OAuth credentials are missing",
            ))?;
            let access = token(oauth.get("accessToken"))?;
            if super::time_at(oauth, &["expiresAt"])
                .is_some_and(|expiry| expiry <= context.clock.unix_seconds())
            {
                return Err(ReadError::new(
                    AccountStatus::Expired,
                    "Claude login has expired",
                ));
            }

            let body = request_json(
                context.http,
                get_request(
                    "https://api.anthropic.com/api/oauth/usage",
                    vec![
                        bearer(&access),
                        ("anthropic-beta", "oauth-2025-04-20".to_owned()),
                    ],
                ),
            )
            .await?;
            let windows = [("5h", "five_hour"), ("Wk", "seven_day")]
                .into_iter()
                .map(|(label, key)| {
                    let block = body.get(key).unwrap_or(&serde_json::Value::Null);
                    UsageWindow::new(
                        label,
                        number(block, &["utilization"]).and_then(remaining_from_used),
                        block.get("resets_at").and_then(timestamp),
                    )
                })
                .collect();
            Ok(ProviderUsage::new(
                text(oauth, &["subscriptionType"]),
                windows,
            ))
        })
    }
}

fn parse_credentials(bytes: &[u8]) -> Result<serde_json::Value, ReadError> {
    let auth: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "Claude credentials are invalid JSON",
        )
    })?;
    let oauth = at(&auth, &["claudeAiOauth"]).ok_or(ReadError::new(
        AccountStatus::InvalidData,
        "Claude OAuth credentials are missing",
    ))?;
    token(oauth.get("accessToken"))?;
    Ok(auth)
}
