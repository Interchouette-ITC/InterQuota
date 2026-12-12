use super::{LocalProvider, ProviderUsage, at, bearer, get_request, number, time_at};
use crate::model::{Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, ReaderFuture, required_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::OpencodeGo
    }

    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let auth = required_json(
                context.files,
                &context
                    .locations
                    .data
                    .join("opencode-console/credential.json"),
            )?;
            let access = token(auth.get("access"))?;
            let response = context
                .http
                .send(get_request(
                    "https://opencode.ai/zen/go/v1/usage",
                    vec![bearer(&access), ("user-agent", "InterQuota/0.1".to_owned())],
                ))
                .await?;
            if response.status == 403 && !response.challenge {
                return Err(ReadError::new(
                    crate::model::AccountStatus::Unauthorized,
                    "OpenCode Go subscription is unavailable",
                ));
            }
            let body = match response.status {
                200..=299 => response.json,
                401 => {
                    return Err(ReadError::new(
                        crate::model::AccountStatus::Unauthorized,
                        "OpenCode login was rejected",
                    ));
                }
                _ => {
                    return Err(ReadError::new(
                        crate::model::AccountStatus::Unavailable,
                        "OpenCode usage request failed",
                    ));
                }
            };
            let names = [("rolling", "5h"), ("weekly", "Wk"), ("monthly", "Mo")];
            let mut windows = names
                .into_iter()
                .filter_map(|(key, label)| {
                    let entry = at(&body, &["usage", key])?;
                    let used = number(entry, &["percent"])?;
                    let mut reset = time_at(entry, &["resetsAt"]);
                    if key == "rolling"
                        && used == 0.0
                        && reset.is_some_and(|when| {
                            when.checked_sub(context.clock.unix_seconds())
                                .is_some_and(|seconds| seconds >= 5 * 3600 - 120)
                        })
                    {
                        reset = None;
                    }
                    Some(UsageWindow::new(label, remaining_from_used(used), reset))
                })
                .collect::<Vec<_>>();
            windows.shrink_to_fit();
            let mut result = ProviderUsage::new(None, windows);
            if result.windows.is_empty() {
                result.note = Some("No usage windows reported".to_owned());
            }
            Ok(result)
        })
    }
}
