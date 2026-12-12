use std::path::PathBuf;

use gpui::{
    App, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div,
    prelude::*, px, svg,
};
use gpui_kit::component::{
    ActiveTheme, Disableable, IconName, WindowExt,
    button::{Button, ButtonVariant, ButtonVariants},
    notification::Notification,
    scroll::ScrollableElement,
};
use interquota_core::{
    Account, AccountStatus, Provider,
    adapters::{OsExternalSecrets, OsFiles, ReqwestHttp, SystemClock, system_locations},
    ports::ReaderContext,
    service::UsageService,
    store::{Repository, SqliteStore},
};

const PROVIDER_ORDER: [Provider; 9] = [
    Provider::Antigravity,
    Provider::Claude,
    Provider::Codex,
    Provider::Cursor,
    Provider::GithubCopilot,
    Provider::Grok,
    Provider::Kiro,
    Provider::OpencodeGo,
    Provider::Kimi,
];

pub struct ProvidersPage {
    accounts: Vec<Account>,
    busy: Option<Provider>,
    loading: bool,
}

impl ProvidersPage {
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            accounts: Vec::new(),
            busy: None,
            loading: false,
        };
        page.reload_accounts(window, cx);
        page
    }

    fn reload_accounts(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.loading || self.busy.is_some() {
            return;
        }
        self.loading = true;
        cx.notify();
        let task = cx.background_spawn(async { guarded(load_accounts) });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                page.loading = false;
                page.apply_result(result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_result(
        &mut self,
        result: Result<Vec<Account>, String>,
        window: &mut Window,
        cx: &mut App,
    ) {
        match result {
            Ok(accounts) => self.accounts = accounts,
            Err(error) => window.push_notification(Notification::error(error), cx),
        }
    }

    fn refresh(&mut self, provider: Provider, window: &Window, cx: &mut Context<Self>) {
        if self.loading || self.busy.is_some() {
            return;
        }
        self.busy = Some(provider);
        cx.notify();
        let task = cx.background_spawn(async move { guarded(|| refresh_local(provider)) });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                page.busy = None;
                page.apply_result(result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn row(&self, provider: Provider, narrow: bool, cx: &Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let accounts: Vec<_> = self
            .accounts
            .iter()
            .filter(|item| item.provider == provider)
            .collect();
        let local = accounts
            .iter()
            .find(|item| item.id == format!("local:{}", provider.slug()));
        let status = local.map(|item| item.status);
        let detail = local.and_then(|item| item.error.clone());

        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(name(provider)),
                    )
                    .when_some(
                        account_count(
                            accounts
                                .iter()
                                .filter(|item| item.status != AccountStatus::Missing)
                                .count(),
                        ),
                        |row, count| {
                            row.child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.primary)
                                    .child(count),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(description(provider)),
            );

        if let Some(detail) = detail {
            body = body.child(div().text_sm().text_color(theme.danger).child(detail));
        }
        for item in &accounts {
            if !item.id.starts_with("local:") {
                let label = item.label.as_deref().unwrap_or(&item.id);
                body = body.child(div().text_sm().child(format!(
                    "{}: {}",
                    label,
                    status_label(item.status)
                )));
            }
        }

        let content = div()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .flex_1()
            .child(provider_icon(provider, cx))
            .child(body);

        div()
            .flex()
            .when(narrow, |row| row.flex_col().items_stretch())
            .when(!narrow, Styled::items_center)
            .gap_3()
            .min_w_0()
            .p(px(10.0))
            .rounded(theme.radius)
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .child(content)
            .child(self.actions(provider, status, cx))
    }

    fn actions(
        &self,
        provider: Provider,
        status: Option<AccountStatus>,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let slug = provider.slug();
        let mut actions = div().flex().flex_wrap().justify_end().gap_2();
        if provider.can_read_local() {
            actions = actions.child(
                action_button(format!("import-{slug}"))
                    .icon(IconName::Plus)
                    .label("Import local")
                    .with_variant(import_variant(status))
                    .when(status.is_some(), Button::outline)
                    .loading(self.busy == Some(provider))
                    .disabled(self.loading)
                    .on_click(cx.listener(move |page, _, window, cx| {
                        page.refresh(provider, window, cx);
                    })),
            );
        }
        let connect = action_button(format!("connect-{slug}"))
            .primary()
            .outline()
            .icon(IconName::ExternalLink)
            .label("Connect");
        if provider.can_connect() {
            actions = actions.child(connect);
        } else {
            // Keeps Import local in the same column as rows that also have Connect.
            actions = actions.child(div().invisible().child(connect.disabled(true)));
        }
        actions
    }
}

fn action_button(id: String) -> Button {
    Button::new(SharedString::from(id)).h(px(40.0)).px(px(16.0))
}

fn account_count(count: usize) -> Option<String> {
    if count == 0 {
        return None;
    }
    let noun = if count > 1 { "ACCOUNTS" } else { "ACCOUNT" };
    Some(format!("{count} {noun}"))
}

const fn import_variant(status: Option<AccountStatus>) -> ButtonVariant {
    match status {
        None => ButtonVariant::Default,
        Some(AccountStatus::Ready | AccountStatus::Imported) => ButtonVariant::Success,
        Some(AccountStatus::Missing | AccountStatus::Expired | AccountStatus::Unauthorized) => {
            ButtonVariant::Warning
        }
        Some(AccountStatus::Unavailable | AccountStatus::InvalidData) => ButtonVariant::Danger,
    }
}

const fn description(provider: Provider) -> &'static str {
    match provider {
        Provider::GithubCopilot => "AI coding assistance from GitHub.",
        Provider::Codex => "OpenAI's coding agent for development tasks.",
        Provider::Antigravity => "Google's agentic development environment.",
        Provider::Claude => "Anthropic's Claude Code assistant.",
        Provider::Kiro => "AI-assisted development with Kiro.",
        Provider::Cursor => "The AI-powered code editor.",
        Provider::Grok => "xAI's Grok command-line assistant.",
        Provider::OpencodeGo => "Usage for the OpenCode Go subscription.",
        Provider::Kimi => "Moonshot AI's Kimi coding assistant.",
    }
}

fn provider_icon(provider: Provider, cx: &Context<ProvidersPage>) -> gpui::Div {
    let icon: &[u8] = match provider {
        Provider::GithubCopilot => include_bytes!("../assets/brand-icons/githubcopilot.svg"),
        Provider::Codex => include_bytes!("../assets/brand-icons/codex.svg"),
        Provider::Antigravity => include_bytes!("../assets/brand-icons/antigravity.svg"),
        Provider::Claude => include_bytes!("../assets/brand-icons/claude.svg"),
        Provider::Kiro => include_bytes!("../assets/brand-icons/kiro.svg"),
        Provider::Cursor => include_bytes!("../assets/brand-icons/cursor.svg"),
        Provider::Grok => include_bytes!("../assets/brand-icons/grok.svg"),
        Provider::OpencodeGo => include_bytes!("../assets/brand-icons/opencode.svg"),
        Provider::Kimi => include_bytes!("../assets/brand-icons/kimi.svg"),
    };
    let theme = cx.theme();
    div()
        .size(px(42.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(svg().data(icon).size(px(20.0)).text_color(theme.foreground))
}

impl Render for ProvidersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = window.viewport_size().width < px(600.0);
        let rows: Vec<_> = PROVIDER_ORDER
            .into_iter()
            .map(|provider| self.row(provider, narrow, cx))
            .collect();
        let theme = cx.theme();
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .p_6()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_3()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Providers"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("Manage provider accounts and import local sign-ins."),
                    ),
            );
        if self.loading {
            page = page.child("Loading accounts...");
        }
        page.child(
            div()
                .id("providers-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(div().flex().flex_col().gap_2().pr_3().children(rows)),
        )
    }
}

const fn name(provider: Provider) -> &'static str {
    match provider {
        Provider::GithubCopilot => "GitHub Copilot",
        Provider::Codex => "Codex",
        Provider::Antigravity => "Antigravity",
        Provider::Claude => "Claude",
        Provider::Kiro => "Kiro",
        Provider::Cursor => "Cursor",
        Provider::Grok => "Grok",
        Provider::OpencodeGo => "OpenCode Go",
        Provider::Kimi => "Kimi",
    }
}

const fn status_label(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Ready => "Ready",
        AccountStatus::Missing => "Not installed or signed in",
        AccountStatus::Expired => "Expired",
        AccountStatus::Unauthorized => "Sign-in required",
        AccountStatus::Unavailable => "Unavailable",
        AccountStatus::InvalidData => "Invalid data",
        AccountStatus::Imported => "Imported",
    }
}

fn database_path() -> Result<PathBuf, String> {
    let path = dirs::data_dir()
        .ok_or_else(|| "Could not locate the application data directory".to_owned())?
        .join("InterQuota");
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Could not create the application data directory: {error}"))?;
    Ok(path.join("interquota.sqlite"))
}

fn read_accounts(store: &SqliteStore) -> Result<Vec<Account>, String> {
    store
        .accounts()
        .map_err(|error| format!("Could not load accounts: {error}"))
}

/// Turns a panic in a background job into an error, so the awaiting task is not cancelled.
fn guarded(job: impl FnOnce() -> Result<Vec<Account>, String>) -> Result<Vec<Account>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown error".to_owned());
        Err(format!("The account job failed: {message}"))
    })
}

fn stopped() -> Result<Vec<Account>, String> {
    Err("The account job stopped before finishing".to_owned())
}

fn load_accounts() -> Result<Vec<Account>, String> {
    let store = SqliteStore::open(&database_path()?)
        .map_err(|error| format!("Could not open the account database: {error}"))?;
    read_accounts(&store)
}

fn refresh_local(provider: Provider) -> Result<Vec<Account>, String> {
    let locations =
        system_locations().ok_or_else(|| "Could not locate the home directory".to_owned())?;
    let http = ReqwestHttp::new().map_err(|error| error.to_string())?;
    let store = SqliteStore::open(&database_path()?)
        .map_err(|error| format!("Could not open the account database: {error}"))?;
    let mut service = UsageService::new(store);
    let context = ReaderContext {
        files: &OsFiles,
        http: &http,
        clock: &SystemClock,
        external: &OsExternalSecrets,
        locations: &locations,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Could not start the refresh runtime: {error}"))?;
    runtime
        .block_on(service.refresh_local(provider, &context))
        .map_err(|error| format!("Could not refresh provider: {error}"))?;
    read_accounts(&service.into_repository())
}

#[cfg(test)]
mod tests {
    use super::*;
    use interquota_core::{AccountSource, Reading, UsageWindow};

    #[test]
    fn provider_order_includes_every_provider_with_kimi_last() {
        assert_eq!(PROVIDER_ORDER.last(), Some(&Provider::Kimi));
        assert!(
            PROVIDER_ORDER[..PROVIDER_ORDER.len() - 1]
                .windows(2)
                .all(|pair| name(pair[0]) < name(pair[1]))
        );
        for provider in Provider::ALL {
            assert_eq!(
                PROVIDER_ORDER
                    .iter()
                    .filter(|item| **item == provider)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn account_count_uses_uppercase_singular_and_plural() {
        assert_eq!(account_count(0), None);
        assert_eq!(account_count(1).as_deref(), Some("1 ACCOUNT"));
        assert_eq!(account_count(2).as_deref(), Some("2 ACCOUNTS"));
    }

    #[test]
    fn import_button_uses_status_colors() {
        assert_eq!(import_variant(None), ButtonVariant::Default);
        assert_eq!(
            import_variant(Some(AccountStatus::Ready)),
            ButtonVariant::Success
        );
        assert_eq!(
            import_variant(Some(AccountStatus::Missing)),
            ButtonVariant::Warning
        );
        assert_eq!(
            import_variant(Some(AccountStatus::Unavailable)),
            ButtonVariant::Danger
        );
    }

    #[test]
    fn account_list_keeps_failed_state() {
        let mut store = SqliteStore::memory().unwrap();
        let account = Account {
            provider: Provider::Codex,
            id: "local:codex".to_owned(),
            label: None,
            source: AccountSource::Local,
            status: AccountStatus::Ready,
            updated_at: 1,
            error: None,
        };
        let reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at: 1,
            account_label: None,
            windows: vec![UsageWindow::new("weekly", Some(75), None)],
            note: None,
        };
        store.save(&account, Some(&reading)).unwrap();
        let failed = Account {
            status: AccountStatus::Unavailable,
            error: Some("provider request failed".to_owned()),
            ..account
        };
        store.save(&failed, None).unwrap();

        let displayed = read_accounts(&store).unwrap();
        assert_eq!(displayed.len(), 1);
        assert_eq!(displayed[0].status, AccountStatus::Unavailable);
    }
}
