//! Browser authorization and API key entry from the existing Providers page.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, ParentElement, Styled, WeakEntity, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_kit::component::{
    ActiveTheme, IconName, WindowExt,
    button::ButtonVariants,
    dialog::DialogId,
    input::{Input, InputState},
    notification::Notification,
};
use interquota_core::{
    Account, Provider,
    adapters::{OsSecrets, ReqwestHttp, SystemClock},
    connection::{ConnectAttempt, ConnectedAccount, ConnectionError, START_TIMEOUT},
    ports::Clock,
    service::UsageService,
};
use tokio::sync::oneshot;

use crate::components;

use super::{
    Busy, ProviderAction, ProvidersPage, account_runtime, action_button, guarded, name, open_store,
    read_accounts, reader_context, stopped,
};

enum ConnectInput {
    Browser(ConnectAttempt, Option<String>),
    Key(String),
}

struct ConnectForm {
    provider: Provider,
    page: WeakEntity<ProvidersPage>,
    pending: RefCell<Option<FormRequest>>,
    cancel: RefCell<Option<oneshot::Sender<()>>>,
    dialog: Cell<Option<DialogId>>,
}

enum FormRequest {
    Browser(ConnectAttempt),
    Key,
}

impl ConnectForm {
    fn submit(&self, value: Option<String>, window: &Window, cx: &mut Context<ProvidersPage>) {
        let Some(dialog) = self.dialog.get() else {
            return;
        };
        let Some(request) = self.pending.borrow_mut().take() else {
            return;
        };
        let input = match request {
            FormRequest::Browser(attempt) => ConnectInput::Browser(attempt, value),
            FormRequest::Key => ConnectInput::Key(value.unwrap_or_default()),
        };
        let (sender, receiver) = oneshot::channel();
        *self.cancel.borrow_mut() = Some(sender);
        // Automatic sign-in starts inside an existing page update.
        ProvidersPage::finish_connect(self.provider, input, receiver, dialog, window, cx);
        cx.notify();
    }

    fn cancel(&self, cx: &mut App) {
        if let Some(sender) = self.cancel.borrow_mut().take() {
            let _ = sender.send(());
        }
        if self.pending.borrow_mut().take().is_some()
            && let Some(page) = self.page.upgrade()
        {
            page.update(cx, |page, cx| {
                page.busy.remove(&self.provider);
                cx.notify();
            });
        }
    }
}

impl ProvidersPage {
    pub(super) fn connect(
        &mut self,
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.begin(
            provider,
            Busy::Provider(ProviderAction::Connect),
            window,
            cx,
        ) {
            return;
        }
        tracing::info!(provider = provider.slug(), "Started connecting an account");
        if provider == Provider::OpencodeGo {
            Self::connect_dialog(provider, FormRequest::Key, window, cx);
            return;
        }
        let task = cx.background_spawn(async move {
            guarded(|| {
                let http = ReqwestHttp::new().map_err(|error| error.to_string())?;
                account_runtime()?.block_on(async {
                    tokio::time::timeout(START_TIMEOUT, ConnectAttempt::begin(provider, &http))
                        .await
                        .map_err(|_| "Could not start sign-in before it timed out".to_owned())?
                        .map_err(|error| match (provider, error) {
                            (Provider::Codex, ConnectionError::CallbackPort) =>
                                "Codex sign-in needs local port 1455. Finish any other sign-in and retry, or use Import local.".to_owned(),
                            (_, error) => error.to_string(),
                        })
                })
            })
        });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                match result {
                    Ok(attempt) => {
                        Self::connect_dialog(provider, FormRequest::Browser(attempt), window, cx);
                    }
                    Err(error) => {
                        page.busy.remove(&provider);
                        tracing::error!(provider = provider.slug(), %error, "Sign-in failed");
                        window.push_notification(Notification::error(error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn connect_dialog(
        provider: Provider,
        request: FormRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (url, code, input) = match &request {
            FormRequest::Browser(attempt) => {
                let input = attempt.needs_code().then(|| {
                    cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder("Authorization code or callback URL")
                    })
                });
                (
                    Some(attempt.url().to_owned()),
                    attempt.user_code().map(str::to_owned),
                    input,
                )
            }
            FormRequest::Key => (
                None,
                None,
                Some(cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("OpenCode Go API key")
                        .masked(true)
                })),
            ),
        };
        let title = if provider == Provider::OpencodeGo {
            "Add OpenCode Go key".to_owned()
        } else {
            format!("Connect {}", name(provider))
        };
        let auto = input.is_none();
        let form = Rc::new(ConnectForm {
            provider,
            page: cx.entity().downgrade(),
            pending: RefCell::new(Some(request)),
            cancel: RefCell::new(None),
            dialog: Cell::new(None),
        });
        let dialog = window.open_dialog(cx, {
            let form = form.clone();
            let url = url.clone();
            move |dialog, _, cx| {
                let dismiss = form.clone();
                dialog
                    .centered()
                    .title(title.clone())
                    .w(px(520.))
                    .on_close(move |_, _, cx| dismiss.cancel(cx))
                    .child(connect_form(
                        &form,
                        url.as_deref(),
                        code.as_deref(),
                        input.as_ref(),
                        cx,
                    ))
            }
        });
        form.dialog.set(Some(dialog));
        if let Some(url) = url {
            crate::about::open_link(&url, cx);
        }
        if auto {
            form.submit(None, window, cx);
        }
    }

    fn finish_connect(
        provider: Provider,
        input: ConnectInput,
        cancel: oneshot::Receiver<()>,
        dialog: DialogId,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let task = cx.background_spawn(async move { guarded(|| save_connection(input, cancel)) });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                page.busy.remove(&provider);
                match result {
                    Ok(Some(accounts)) => {
                        window.close_dialog_by_id(dialog, cx);
                        page.replace_provider(provider, accounts);
                        super::usage_changed(cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        window.close_dialog_by_id(dialog, cx);
                        tracing::error!(provider = provider.slug(), %error, "Connection failed");
                        window.push_notification(Notification::error(error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn connect_form(
    form: &Rc<ConnectForm>,
    url: Option<&str>,
    code: Option<&str>,
    input: Option<&Entity<InputState>>,
    cx: &App,
) -> gpui::AnyElement {
    let browser = url.map(|url| {
        let target = url.to_owned();
        action_button("provider-browser".to_owned())
            .outline()
            .icon(IconName::ExternalLink)
            .label("Open browser")
            .on_click(move |_, _, cx| crate::about::open_link(&target, cx))
    });
    let copy_link = url.map(|url| {
        let link = url.to_owned();
        action_button("provider-copy-link".to_owned())
            .outline()
            .icon(IconName::Copy)
            .label("Copy link")
            .tooltip("Copy the sign-in link to open it in any browser")
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
            })
    });
    let device_code = code.map(|code| {
        let copy = code.to_owned();
        components::device_code::render(
            div()
                .text_lg()
                .font_family("monospace")
                .child(code.to_owned()),
            action_button("provider-copy-code".to_owned())
                .outline()
                .label("Copy code")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                }),
        )
    });
    let cancel = form.clone();
    let cancel_button = action_button("provider-cancel".to_owned())
        .outline()
        .label("Cancel")
        .on_click(move |_, window, cx| {
            cancel.cancel(cx);
            window.close_dialog(cx);
        });
    let submit_button = input.map(|input| {
        let input = input.clone();
        let submit = form.clone();
        let can_submit = form.pending.borrow().is_some();
        let action = if url.is_some() { "Connect" } else { "Add key" };
        action_button("provider-submit".to_owned())
            .primary()
            .label(action)
            .loading(!can_submit)
            .when(!can_submit, Styled::cursor_default)
            .on_click(move |_, window, cx| {
                let value = input.read(cx).value();
                if value.trim().is_empty() {
                    let message = if action == "Connect" {
                        "Paste the authorization code"
                    } else {
                        "Enter an OpenCode Go API key"
                    };
                    window.push_notification(Notification::warning(message), cx);
                    return;
                }
                if let Some(page) = submit.page.upgrade() {
                    page.update(cx, |_, cx| {
                        submit.submit(Some(value.to_string()), window, cx);
                    });
                }
            })
    });
    let actions = components::connect_actions::render(
        components::optional(browser),
        components::optional(copy_link),
        cancel_button,
        components::optional(submit_button),
    );
    components::connect_dialog::render(
        cx.theme().is_dark(),
        url.is_some(),
        input.is_some(),
        components::optional(device_code),
        components::optional(input.map(Input::new)),
        actions,
    )
}

fn save_connection(
    input: ConnectInput,
    mut cancel: oneshot::Receiver<()>,
) -> Result<Option<Vec<Account>>, String> {
    let (http, locations) = reader_context()?;
    let context = super::context(&http, &locations);
    let account = account_runtime()?
        .block_on(async {
            let complete = async {
                match input {
                    ConnectInput::Browser(attempt, code) => {
                        attempt.complete(&context, code.as_deref()).await
                    }
                    ConnectInput::Key(key) => {
                        ConnectedAccount::from_opencode_key(&key, &context).await
                    }
                }
            };
            tokio::pin!(complete);
            tokio::select! {
                biased;
                _ = &mut cancel => Ok(None),
                result = &mut complete => result.map(Some),
            }
        })
        .map_err(|error| error.to_string())?;
    let Some(account) = account else {
        return Ok(None);
    };
    if !matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return Ok(None);
    }
    let mut service = UsageService::new(open_store()?);
    let account = service
        .save_connection(account, &OsSecrets, SystemClock.unix_seconds())
        .map_err(|error| error.to_string())?;
    tracing::info!(
        provider = account.provider.slug(),
        account = super::account_label(&account),
        "Connected account"
    );
    read_accounts(&service.into_repository()).map(Some)
}
