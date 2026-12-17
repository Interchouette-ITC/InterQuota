mod connect;
mod identity;
/// Drag-and-drop reorder helpers for provider cards.
pub mod reorder;

use crate::preferences::{ProviderOrder, Views};
use crate::{components, datetime};

use std::{collections::HashMap, path::PathBuf};

use gpui::{
    App, Context, IntoElement, ParentElement, Pixels, Render, SharedString, Styled, Window, div,
    prelude::*, px, svg,
};
use gpui_kit::component::{
    ActiveTheme, IconName, WindowExt,
    button::{Button, ButtonVariants},
    notification::Notification,
    scroll::ScrollableElement,
};
use interquota_core::{
    Account, AccountSource, AccountStatus, Provider, Reading,
    adapters::{OsExternalSecrets, OsFiles, OsSecrets, ReqwestHttp, SystemClock, system_locations},
    ports::{Locations, ReaderContext},
    service::{ImportReport, UsageService},
    store::SqliteStore,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProviderAction {
    Import,
    Connect,
}

#[derive(PartialEq, Eq)]
enum Busy {
    Provider(ProviderAction),
    Account(AccountAction, String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountAction {
    Refresh,
    Remove,
}

/// Displays provider actions and the account identities stored on this device.
pub struct ProvidersPage {
    accounts: Vec<Account>,
    busy: HashMap<Provider, Busy>,
    loading: bool,
    reorder: reorder::Preview,
}

impl ProvidersPage {
    /// Creates the Providers page and starts loading stored accounts.
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Views>(|_, cx| cx.notify()).detach();
        let mut page = Self {
            accounts: Vec::new(),
            busy: HashMap::new(),
            loading: false,
            reorder: reorder::Preview::default(),
        };
        page.reload_accounts(window, cx);
        page
    }

    fn reload_accounts(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.loading = true;
        cx.notify();
        let task = cx.background_spawn(async { guarded(load_accounts) });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                page.loading = false;
                match result {
                    Ok(accounts) => {
                        tracing::debug!(accounts = accounts.len(), "Loaded provider accounts");
                        page.accounts = accounts;
                    }
                    Err(error) => {
                        tracing::error!(%error, "Could not load stored provider accounts");
                        window.push_notification(Notification::error(error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Serialize writes to one provider without changing the controls on other rows.
    fn begin(
        &mut self,
        provider: Provider,
        job: Busy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.busy.get(&provider) == Some(&job) {
            return false;
        }
        if self.loading || self.busy.contains_key(&provider) {
            window.push_notification(
                Notification::info(format!("{} is still updating.", name(provider))),
                cx,
            );
            return false;
        }
        self.busy.insert(provider, job);
        cx.notify();
        true
    }

    fn replace_provider(&mut self, provider: Provider, accounts: Vec<Account>) {
        // Another provider may have completed after this database snapshot was taken.
        self.accounts.retain(|account| account.provider != provider);
        self.accounts.extend(
            accounts
                .into_iter()
                .filter(|account| account.provider == provider),
        );
    }

    fn import(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        if !self.begin(provider, Busy::Provider(ProviderAction::Import), window, cx) {
            return;
        }
        let task = cx.background_spawn(async move { guarded(|| import_local(provider)) });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                page.busy.remove(&provider);
                let notice = match result {
                    Ok((accounts, report)) => {
                        tracing::info!(
                            provider = provider.slug(),
                            imported = report.imported,
                            existing = report.existing,
                            issues = report.issues.len(),
                            "Imported local accounts"
                        );
                        page.replace_provider(provider, accounts);
                        usage_changed(cx);
                        import_notification(provider, &report)
                    }
                    Err(error) => {
                        tracing::error!(provider = provider.slug(), %error, "Import failed");
                        Notification::error(error)
                    }
                };
                // Replace a previous scan result for this provider, even on failure.
                window.push_notification(notice.id1::<ImportReport>(provider.slug()), cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn account_job(
        &mut self,
        provider: Provider,
        action: AccountAction,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.begin(provider, Busy::Account(action, id.clone()), window, cx) {
            return;
        }
        let label = self
            .accounts
            .iter()
            .find(|account| account.provider == provider && account.id == id)
            .map_or_else(|| id.clone(), |account| account_label(account).to_owned());
        let task = cx.background_spawn(async move {
            guarded(|| {
                let mut service = UsageService::new(open_store()?);
                if action == AccountAction::Refresh {
                    let (http, locations) = reader_context()?;
                    account_runtime()?
                        .block_on(service.refresh_account(
                            provider,
                            &id,
                            &OsSecrets,
                            &context(&http, &locations),
                        ))
                        .map_err(|error| error.to_string())?;
                } else {
                    service
                        .disconnect(provider, &id, &OsSecrets)
                        .map_err(|error| error.to_string())?;
                }
                read_accounts(&service.into_repository())
            })
        });
        cx.spawn_in(window, async move |page, cx| {
            let result = task.fallible().await.unwrap_or_else(stopped);
            let _ = page.update_in(cx, |page, window, cx| {
                page.busy.remove(&provider);
                match result {
                    Ok(accounts) => {
                        if action == AccountAction::Refresh {
                            tracing::info!(provider = provider.slug(), account = %label, "Refreshed account");
                        } else {
                            tracing::info!(provider = provider.slug(), account = %label, "Removed account");
                        }
                        page.replace_provider(provider, accounts);
                        usage_changed(cx);
                    }
                    Err(error) => {
                        tracing::error!(provider = provider.slug(), account = %label, %error, "Account update failed");
                        window.push_notification(Notification::error(error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn row(&self, provider: Provider, window: &Window, cx: &Context<Self>) -> gpui::AnyElement {
        div()
            .id(provider.slug())
            .flex_shrink_0()
            .child(components::provider_row::render(
                cx.theme().is_dark(),
                self.provider_details(provider, window, cx),
                self.row_actions(provider, window.viewport_size().width, cx),
            ))
            .into_any_element()
    }

    // Keep identity layout independent of the number of actions on the right.
    fn provider_details(
        &self,
        provider: Provider,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let width = window.viewport_size().width;
        let accounts = self.provider_accounts(provider);
        let compact = width < px(COMPACT_PROFILES);
        let identities =
            (!accounts.is_empty()).then(|| Self::identities(provider, &accounts, window, cx));
        components::provider_details::render(
            cx.theme().is_dark(),
            reorder::handle(provider, reorder::grip_icon(provider, 42., cx)),
            identities,
            compact,
            (!compact && !accounts.is_empty()).then(|| f32::from(description_width(width))),
            components::truncated(name(provider)),
            components::truncated(description(provider)),
        )
    }

    fn row_actions(
        &self,
        provider: Provider,
        width: Pixels,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let busy = self.busy.get(&provider);
        let compact = width < px(COMPACT_ACTIONS);
        if width < px(OVERFLOW_WIDTH) {
            let loading = matches!(busy, Some(Busy::Provider(_)));
            let menu = action_button(format!("actions-{}", provider.slug()))
                .outline()
                .icon(IconName::Ellipsis)
                .accessibility_label(format!("{} actions", name(provider)))
                .tooltip("Provider actions")
                .on_click(cx.listener(move |_, _, window, cx| {
                    Self::open_accounts(provider, window, cx);
                }))
                .loading(loading)
                .when(loading, Styled::cursor_default)
                .w(px(40.))
                .px_1();
            return components::provider_actions::render(
                cx.theme().is_dark(),
                false,
                [menu.into_any_element()],
                None,
            );
        }
        let buttons = provider_buttons(provider, compact).map(|(action, button)| {
            let loading = busy == Some(&Busy::Provider(action));
            button
                .loading(loading)
                .when(loading, Styled::cursor_default)
                .on_click(cx.listener(move |page, _, window, cx| {
                    page.start(provider, action, window, cx);
                }))
                .into_any_element()
        });
        // Kimi still reserves the Connect column to align Import local.
        let spacer = (!provider.can_connect()).then(|| f32::from(action_width(compact)));
        components::provider_actions::render(cx.theme().is_dark(), false, buttons, spacer)
    }

    fn start(
        &mut self,
        provider: Provider,
        action: ProviderAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ProviderAction::Import => self.import(provider, window, cx),
            ProviderAction::Connect => self.connect(provider, window, cx),
        }
    }

    fn details_button(provider: Provider, cx: &Context<Self>) -> Button {
        let hint = format!("Manage {} accounts", name(provider));
        action_button(format!("accounts-{}", provider.slug()))
            .accessibility_label(hint.clone())
            .tooltip(hint)
            .on_click(
                cx.listener(move |_, _, window, cx| Self::open_accounts(provider, window, cx)),
            )
    }

    fn identities(
        provider: Provider,
        accounts: &[&Account],
        window: &Window,
        cx: &Context<Self>,
    ) -> Button {
        let width = window.viewport_size().width;
        let avatar_only = width < px(COMPACT_PROFILES);
        let padding = px(if avatar_only { 6. } else { PROFILE_PADDING });
        let (visible, gap) = if avatar_only || accounts.len() <= 1 {
            (accounts.len().min(1), px(8.))
        } else {
            let widths = accounts.iter().map(|account| {
                let name = row_label(account, accounts);
                identity::profile_width(identity::label_width(name, window))
            });
            account_layout(account_space(width) - padding * 2., widths, |remaining| {
                identity::label_width(&format!("+{remaining}"), window)
            })
        };
        let theme = cx.theme();
        let summary = Self::details_button(provider, cx)
            .ghost()
            .w_auto()
            .when(!avatar_only, |button| button.max_w(account_space(width)))
            .flex_shrink_1()
            .h(px(PROFILE_HEIGHT))
            .px(padding)
            .bg(if theme.is_dark() {
                theme.popover
            } else {
                theme.background
            })
            .min_w_0();
        let mut hints = Vec::new();
        let mut shown = Vec::new();
        for account in accounts.iter().take(visible) {
            hints.push(account_label(account).to_owned());
            shown.push(if avatar_only {
                identity::avatar(account).into_any_element()
            } else {
                identity::identity(account, row_label(account, accounts), cx)
            });
        }
        let more = (accounts.len() > visible).then(|| {
            let more = format!("+{}", accounts.len() - visible);
            hints.push(more.clone());
            components::account_summary::render(theme.is_dark(), more)
        });
        let profiles =
            components::account_profiles::render(theme.is_dark(), gap < px(8.), shown, more);
        let tooltip = if let [account] = accounts {
            format!("Manage {}", account_label(account))
        } else {
            format!("View all {} {} accounts", accounts.len(), name(provider))
        };
        summary
            .child(profiles)
            .accessibility_label(format!(
                "Manage {} accounts, {}",
                name(provider),
                hints.join(", ")
            ))
            .tooltip(tooltip)
    }

    fn open_accounts(provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, cx| {
            let Some(entity) = page.upgrade() else {
                return dialog;
            };
            let state = entity.read(cx);
            let accounts = state.provider_accounts(provider);
            let busy = state.busy.get(&provider);
            let viewport = window.viewport_size();
            let stacked = viewport.width < px(580.);
            let rows = accounts
                .iter()
                .map(|account| account_dialog_row(account, &page, busy, stacked, cx));
            let dark = cx.theme().is_dark();
            let list = components::accounts_dialog::render(dark, rows.collect::<Vec<_>>());
            let buttons = provider_buttons(provider, false).map(|(action, button)| {
                let page = page.clone();
                let loading = busy == Some(&Busy::Provider(action));
                button
                    .loading(loading)
                    .when(loading, Styled::cursor_default)
                    .on_click(move |_, window, cx| {
                        if let Some(page) = page.upgrade() {
                            page.update(cx, |page, cx| {
                                page.start(provider, action, window, cx);
                            });
                        }
                    })
                    .into_any_element()
            });
            let footer = components::provider_actions::render(dark, true, buttons, None);
            dialog
                .centered()
                .title(format!("{} accounts", name(provider)))
                .w(px(680.))
                .child(
                    div()
                        .id("provider-accounts-list")
                        .max_h((viewport.height - px(200.)).clamp(px(80.), px(360.)))
                        .overflow_y_scrollbar()
                        .child(list),
                )
                .child(footer)
        });
    }

    fn provider_accounts(&self, provider: Provider) -> Vec<&Account> {
        let mut accounts: Vec<_> = self
            .accounts
            .iter()
            .filter(|item| item.provider == provider)
            .collect();
        accounts.sort_by_key(|account| account_label(account));
        accounts
    }
}

const ACTION_WIDTH: f32 = 144.;
const COMPACT_ACTIONS: f32 = 900.;
const COMPACT_PROFILES: f32 = 720.;
const OVERFLOW_WIDTH: f32 = 520.;
const PROFILE_HEIGHT: f32 = 54.;
const PROFILE_PADDING: f32 = 10.;
const COMPACT_ACTION_WIDTH: f32 = 40.;

const fn action_width(compact: bool) -> Pixels {
    px(if compact {
        COMPACT_ACTION_WIDTH
    } else {
        ACTION_WIDTH
    })
}

fn description_width(width: Pixels) -> Pixels {
    (width * 0.26).min(px(264.))
}

// Profiles start beside the description. Reserve both action columns even
// when a provider only offers one action, so their boundary stays aligned.
fn account_space(width: Pixels) -> Pixels {
    let insets = px(60. + 22.); // Page padding, scrollbar, card border and padding.
    let provider = px(42. + 24.) + description_width(width); // Icon and two gaps.
    let actions = action_width(width < px(COMPACT_ACTIONS)) * 2. + px(8.);
    width - insets - provider - px(12.) - actions
}

// Keep the full names and measure the actual +N label. Tighten the gaps
// before hiding another account. A lone oversized name can still ellipsize.
fn account_layout(
    available: Pixels,
    widths: impl ExactSizeIterator<Item = Pixels>,
    counter_width: impl Fn(usize) -> Pixels,
) -> (usize, Pixels) {
    let count = widths.len();
    let mut used = px(0.);
    let mut gap = px(8.);
    for (index, width) in widths.enumerate() {
        used += width;
        let remaining = count - index - 1;
        let counter = if remaining == 0 {
            px(0.)
        } else {
            counter_width(remaining)
        };
        // One pixel per divider, with a gap on each side and one before +N.
        let gaps = Pixels::from(2 * index + usize::from(remaining > 0));
        let free = available - used - Pixels::from(index) - counter;
        if free < gaps * 5. {
            return (index.max(1), gap);
        }
        if free < gaps * 8. {
            gap = px(5.);
        }
    }
    (count, gap)
}

fn action_button(id: String) -> Button {
    Button::new(SharedString::from(id))
        .h(px(40.))
        .w(px(ACTION_WIDTH))
        .px_2()
        .cursor_pointer()
}

fn provider_buttons(
    provider: Provider,
    compact: bool,
) -> impl Iterator<Item = (ProviderAction, Button)> {
    let button = |id: &str, icon, label: &'static str| {
        let button = action_button(format!("{id}-{}", provider.slug()))
            .icon(icon)
            .accessibility_label(format!("{label} · {}", name(provider)));
        if compact {
            button.w(action_width(compact)).px_1().tooltip(label)
        } else {
            button.label(label)
        }
    };
    let import = provider.can_read_local().then(|| {
        (
            ProviderAction::Import,
            button("import", IconName::Plus, "Import local").when(!compact, |button| {
                button.tooltip(format!(
                    "Find accounts signed in to {} on this device",
                    name(provider)
                ))
            }),
        )
    });
    let connect = provider.can_connect().then(|| {
        let label = if provider == Provider::OpencodeGo {
            "Add key"
        } else {
            "Connect"
        };
        (
            ProviderAction::Connect,
            button("connect", IconName::ExternalLink, label)
                .primary()
                .outline(),
        )
    });
    import.into_iter().chain(connect)
}

fn account_dialog_row(
    account: &Account,
    page: &gpui::WeakEntity<ProvidersPage>,
    busy: Option<&Busy>,
    stacked: bool,
    cx: &App,
) -> gpui::AnyElement {
    let (detail, updated) = account_detail(account);
    let details = components::account_info::render(
        cx.theme().is_dark(),
        account.status != AccountStatus::Ready,
        account_label(account),
        datetime::label(detail, updated),
    );
    components::account_row::render(
        stacked,
        identity::avatar(account),
        details,
        account_buttons(account, page, busy),
    )
}

fn account_buttons(
    account: &Account,
    page: &gpui::WeakEntity<ProvidersPage>,
    busy: Option<&Busy>,
) -> gpui::AnyElement {
    let provider = account.provider;
    let id = account.id.clone();
    let refreshing =
        matches!(busy, Some(Busy::Account(AccountAction::Refresh, active)) if active == &id);
    let removing =
        matches!(busy, Some(Busy::Account(AccountAction::Remove, active)) if active == &id);
    let disconnect = page.clone();
    let refresh = page.clone();
    let refresh_id = id.clone();
    let reconnect = needs_reconnect(account);
    let remove_label = if can_disconnect(account) {
        "Disconnect"
    } else {
        "Remove"
    };
    let remove_hint = match account.source {
        AccountSource::Local => "Only affects InterQuota. Your local sign-in stays unchanged.",
        AccountSource::Connected => "Remove this account and its saved sign-in from InterQuota.",
        AccountSource::Imported => "Remove this account from InterQuota.",
    };
    components::account_actions::render(
        action_button(format!("refresh-{id}"))
            .outline()
            .loading(refreshing)
            .when(refreshing, Styled::cursor_default)
            .label(if reconnect { "Reconnect" } else { "Refresh" })
            .on_click(move |_, window, cx| {
                if let Some(page) = refresh.upgrade() {
                    page.update(cx, |page, cx| {
                        if reconnect {
                            page.connect(provider, window, cx);
                        } else {
                            page.account_job(
                                provider,
                                AccountAction::Refresh,
                                refresh_id.clone(),
                                window,
                                cx,
                            );
                        }
                    });
                }
            }),
        action_button(format!("disconnect-{id}"))
            .outline()
            .loading(removing)
            .when(removing, Styled::cursor_default)
            .label(remove_label)
            .accessibility_label(format!("{remove_label} {}", account_label(account)))
            .tooltip(remove_hint)
            .on_click(move |_, window, cx| {
                if let Some(page) = disconnect.upgrade() {
                    page.update(cx, |page, cx| {
                        page.account_job(provider, AccountAction::Remove, id.clone(), window, cx);
                    });
                }
            }),
    )
}

fn can_disconnect(account: &Account) -> bool {
    account.status == AccountStatus::Ready
        && matches!(
            account.source,
            AccountSource::Local | AccountSource::Connected
        )
}

fn needs_reconnect(account: &Account) -> bool {
    account.source == AccountSource::Connected
        && matches!(
            account.status,
            AccountStatus::Expired
                | AccountStatus::Unauthorized
                | AccountStatus::Missing
                | AccountStatus::InvalidData
        )
}

fn account_detail(account: &Account) -> (String, Option<String>) {
    if account.status == AccountStatus::Ready {
        let source = match account.source {
            AccountSource::Connected => "Connected".to_owned(),
            AccountSource::Local => format!("Local {} account", name(account.provider)),
            AccountSource::Imported => "Imported".to_owned(),
        };
        if let Ok(timestamp) = jiff::Timestamp::from_second(account.updated_at) {
            return (
                format!("{source} · Updated"),
                Some(datetime::format_local(timestamp, "%-d %b %H:%M:%S")),
            );
        }
        return (source, None);
    }
    // Saved diagnostics can come from older readers. Keep the guidance tied to
    // the action available in this dialog, independent of the diagnostic text.
    if needs_reconnect(account) {
        return ("Choose Reconnect to sign in again.".to_owned(), None);
    }
    let provider = name(account.provider);
    let detail = match account.status {
        AccountStatus::Missing
            if account.provider == Provider::Codex
                && account.error.as_deref() == Some("Codex API-key login has no usage window") =>
        {
            "Sign in to Codex with a ChatGPT account.".to_owned()
        }
        AccountStatus::Missing => format!("Switch to this account in {provider}, then refresh."),
        AccountStatus::Expired | AccountStatus::Unauthorized | AccountStatus::InvalidData => {
            format!("Sign in to {provider} again, then refresh.")
        }
        AccountStatus::Unavailable => format!("Couldn’t check {provider}. Try refreshing later."),
        status => status_label(status).to_owned(),
    };
    (detail, None)
}

// The workspace suffix matters when the same person uses more than one workspace.
fn row_label<'a>(account: &'a Account, accounts: &[&Account]) -> &'a str {
    let label = account_label(account);
    if let Some((email, _)) = label.split_once(" · ")
        && email.contains('@')
        && !accounts.iter().any(|other| {
            other.id != account.id && account_label(other).split(" · ").next() == Some(email)
        })
    {
        return email;
    }
    label
}

pub use interquota_core::display::account_label;

const fn description(provider: Provider) -> &'static str {
    interquota_core::display::provider_description(provider)
}

/// A provider's logo tile, `size` pixels square.
pub fn provider_icon(provider: Provider, size: f32, cx: &App) -> gpui::AnyElement {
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
        Provider::Mistral => include_bytes!("../assets/brand-icons/mistral.svg"),
    };
    let theme = cx.theme();
    components::brand_icon::render(
        theme.is_dark(),
        size,
        svg().data(icon).size(px(20.0)).text_color(theme.foreground),
    )
}

impl Render for ProvidersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = ProviderOrder::current(cx)
            .providers()
            .into_iter()
            .map(|provider| self.row(provider, window, cx));
        let rows = self.reorder.column(
            0,
            rows,
            px(8.),
            px(8.),
            |source, slot, window, cx| {
                if let reorder::DraggedItem::Provider(provider) = source
                    && let Err(error) = ProviderOrder::move_provider(provider, slot, cx)
                {
                    tracing::error!(%error, "Could not save provider order");
                    window.push_notification(
                        Notification::error(format!("Could not save provider order: {error}")),
                        cx,
                    );
                }
            },
            cx,
        );
        let list = components::scroll("providers-list", components::provider_list::render([rows]));
        let dark = cx.theme().is_dark();
        let header = components::page_header::render(
            dark,
            "Providers",
            "Manage provider accounts and import local sign-ins.",
            std::iter::empty::<gpui::AnyElement>(),
        );
        components::providers_page::render(dark, self.loading, header, list)
    }
}

pub use interquota_core::display::{provider_name as name, status_label};

fn import_notification(provider: Provider, report: &ImportReport) -> Notification {
    let label = name(provider);
    let summary = match report.imported {
        0 => format!("No new {label} accounts found"),
        1 => format!("{label} · Added 1 account"),
        n => format!("{label} · Added {n} accounts"),
    };
    let Some(issue) = report.issues.first() else {
        return if report.imported == 0 {
            Notification::info(summary)
        } else {
            Notification::success(summary)
        };
    };
    if provider == Provider::Codex
        && issue.status == AccountStatus::Missing
        && (report.imported > 0 || report.existing > 0)
    {
        return Notification::info("To add your ChatGPT account, sign in to Codex with ChatGPT.")
            .title(if report.imported == 0 {
                summary
            } else {
                "Codex API key found".to_owned()
            });
    }
    let (title, message) = import_issue(provider, report, issue.status);
    Notification::warning(message).title(title)
}

/// Returns the title and message for an import issue. The title stays the scan
/// summary when the scan found any account, and the sign-in warning otherwise.
fn import_issue(
    provider: Provider,
    report: &ImportReport,
    status: AccountStatus,
) -> (String, String) {
    let (title, message) = import_warning(provider, status);
    let label = name(provider);
    let title = match (report.imported, report.existing) {
        (0, 0) => title,
        (0, _) => format!("No new {label} accounts found"),
        (1, _) => format!("{label} · Added 1 account"),
        (n, _) => format!("{label} · Added {n} accounts"),
    };
    (title, message)
}

fn import_warning(provider: Provider, status: AccountStatus) -> (String, String) {
    let label = name(provider);
    match status {
        AccountStatus::Missing => (
            format!("No {label} sign-in found"),
            format!("Sign in to {label} on this device, then choose Import local."),
        ),
        AccountStatus::Unavailable => (
            format!("Couldn’t check {label}"),
            "Try again in a few minutes.".to_owned(),
        ),
        AccountStatus::Expired | AccountStatus::Unauthorized => (
            format!("Sign in to {label} again"),
            format!("Open {label} and sign in, then choose Import local."),
        ),
        _ => (
            format!("Couldn’t read your {label} sign-in"),
            format!("Sign in to {label}, then retry Import local."),
        ),
    }
}

fn database_path() -> Result<PathBuf, String> {
    interquota_core::paths::database_path().map_err(|error| error.to_string())
}

fn read_accounts(store: &SqliteStore) -> Result<Vec<Account>, String> {
    interquota_core::query::list_accounts(store)
        .map_err(|error| format!("Could not load accounts: {error}"))
}

/// Turns a panic in a background job into an error, so the awaiting task is not cancelled.
fn guarded<T>(job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown error".to_owned());
        Err(format!("The account job failed: {message}"))
    })
}

fn stopped<T>() -> Result<T, String> {
    Err("The account job stopped before finishing".to_owned())
}

fn open_store() -> Result<SqliteStore, String> {
    SqliteStore::open(&database_path()?)
        .map_err(|error| format!("Could not open the account database: {error}"))
}

/// Builds tray usage cards for an account.
pub fn tray_usage() -> Result<Vec<(Account, Reading)>, String> {
    read_tray_usage(&open_store()?, jiff::Timestamp::now().as_second())
}

/// Every account with its latest saved reading, unfiltered, in provider order.
pub type AccountUsage = Vec<(Account, Option<Reading>)>;

/// Counts changes to saved accounts or usage, so open views can reload.
#[derive(Clone, Copy, Default)]
pub struct UsageRevision(u64);

impl gpui::Global for UsageRevision {}

/// Tells open views that saved accounts or usage changed.
pub fn usage_changed(cx: &mut gpui::App) {
    let next = cx
        .try_global::<UsageRevision>()
        .map_or(1, |revision| revision.0 + 1);
    cx.set_global(UsageRevision(next));
}

/// Builds home usage cards for an account.
pub fn home_usage() -> Result<AccountUsage, String> {
    read_home_usage(&open_store()?)
}

fn read_home_usage(store: &SqliteStore) -> Result<AccountUsage, String> {
    let mut accounts = read_accounts(store)?;
    let order = ProviderOrder::default();
    accounts.sort_by_key(|account| order.rank(account.provider));
    accounts
        .into_iter()
        .map(|account| {
            let reading = store
                .latest(account.provider, &account.id)
                .map_err(|e| e.to_string())?;
            Ok((account, reading))
        })
        .collect()
}

/// Refreshes every saved account, then returns the usage shown on Home.
pub fn refresh_usage() -> Result<AccountUsage, String> {
    refresh_accounts(|_| true).map(|(usage, _)| usage)
}

/// Refreshes one account, then returns the usage shown on Home and the
/// refresh error, if any.
pub fn refresh_one(provider: Provider, id: &str) -> Result<(AccountUsage, Option<String>), String> {
    refresh_accounts(|account| account.provider == provider && account.id == id)
}

fn refresh_accounts(
    selected: impl Fn(&Account) -> bool,
) -> Result<(AccountUsage, Option<String>), String> {
    guarded(|| {
        let store = open_store()?;
        let accounts = read_accounts(&store)?;
        let mut service = UsageService::new(store);
        let (http, locations) = reader_context()?;
        let runtime = account_runtime()?;
        let context = context(&http, &locations);
        let mut failure = None;
        let (mut refreshed, mut failed) = (0_usize, 0_usize);
        for account in accounts.iter().filter(|account| selected(account)) {
            let refresh =
                service.refresh_account(account.provider, &account.id, &OsSecrets, &context);
            if let Err(error) = runtime.block_on(refresh) {
                failed += 1;
                tracing::warn!(
                    provider = account.provider.slug(),
                    account = account_label(account),
                    %error,
                    "Refresh failed"
                );
                failure = Some(format!("{}: {error}", name(account.provider)));
            } else {
                refreshed += 1;
                tracing::debug!(
                    provider = account.provider.slug(),
                    account = account_label(account),
                    "Refreshed account usage"
                );
            }
        }
        tracing::info!(refreshed, failed, "Refreshed usage");
        Ok((read_home_usage(&service.into_repository())?, failure))
    })
}

fn read_tray_usage(store: &SqliteStore, now: i64) -> Result<Vec<(Account, Reading)>, String> {
    let mut accounts = read_accounts(store)?;
    // Keep expired sessions in Providers for reconnection, even with saved usage.
    accounts.retain(|account| account.status != AccountStatus::Expired);
    let order = ProviderOrder::default();
    accounts.sort_by_key(|account| order.rank(account.provider));
    let mut rows = Vec::new();
    for account in accounts {
        let Some(mut reading) = store
            .latest(account.provider, &account.id)
            .map_err(|e| e.to_string())?
        else {
            continue;
        };
        // Keep the provider's windows in order, even unreported or past their
        // reset, but only list accounts with at least one current percentage.
        reading
            .windows
            .retain(|window| window.remaining_percent.is_none_or(|p| p <= 100));
        let current = reading.windows.iter().any(|window| {
            window.remaining_percent.is_some() && window.resets_at.is_none_or(|reset| reset > now)
        });
        if current {
            rows.push((account, reading));
        }
    }
    Ok(rows)
}

fn load_accounts() -> Result<Vec<Account>, String> {
    read_accounts(&open_store()?)
}

fn reader_context() -> Result<(ReqwestHttp, Locations), String> {
    let locations =
        system_locations().ok_or_else(|| "Could not locate the home directory".to_owned())?;
    let http = ReqwestHttp::new().map_err(|error| error.to_string())?;
    Ok((http, locations))
}

fn context<'a>(http: &'a ReqwestHttp, locations: &'a Locations) -> ReaderContext<'a> {
    ReaderContext {
        files: &OsFiles,
        http,
        clock: &SystemClock,
        external: &OsExternalSecrets,
        locations,
    }
}

fn account_runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Could not start the account runtime: {error}"))
}

fn import_local(provider: Provider) -> Result<(Vec<Account>, ImportReport), String> {
    let (http, locations) = reader_context()?;
    let mut service = UsageService::new(open_store()?);
    let report = account_runtime()?
        .block_on(service.import_local(provider, &context(&http, &locations)))
        .map_err(|error| format!("Could not import provider: {error}"))?;
    Ok((read_accounts(&service.into_repository())?, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use interquota_core::store::Repository;
    use interquota_core::{AccountSource, Reading, UsageWindow};

    #[test]
    fn account_capacity_depends_on_text_and_reserves_overflow_only_when_needed() {
        let fit = |widths: &[f32]| {
            account_layout(px(500.), widths.iter().copied().map(px), |_| px(18.)).0
        };
        assert_eq!(fit(&[]), 0);
        assert_eq!(fit(&[700., 120.]), 1);
        assert_eq!(fit(&[130., 130., 130.]), 3);
        assert_eq!(fit(&[130., 345., 130.]), 1);
        assert_eq!(fit(&[130., 320.]), 2);
        assert_eq!(fit(&[140., 240., 240.]), 2);
    }

    #[test]
    fn grok_profiles_use_the_space_before_the_action_columns() {
        // GPUI label widths for alex, casey, drew and samira at example.invalid.
        let widths = [149., 159., 155., 168.].map(|text| identity::profile_width(px(text)));
        for (window, expected) in [(1280., 2), (1440., 3), (1600., 4), (1920., 4)] {
            let space = account_space(px(window));
            let (visible, _) =
                account_layout(space - px(PROFILE_PADDING) * 2., widths.into_iter(), |_| {
                    px(18.)
                });
            assert_eq!(visible, expected, "window width {window}");
            let end = px(101.) + description_width(px(window)) + space;
            assert_eq!(px(window) - end, px(355.)); // Both buttons, gaps and right margin.
        }
    }

    #[test]
    fn fifth_grok_account_keeps_four_names_and_a_single_overflow_count() {
        let available = account_space(px(1600.)) - px(PROFILE_PADDING) * 2.;
        let widths = [149., 159., 155., 168., 165.].map(|text| identity::profile_width(px(text)));
        let (visible, gap) = account_layout(available, widths.into_iter(), |_| px(18.));
        assert_eq!(visible, 4);
        assert_eq!(gap, px(5.));
        assert_eq!(
            account_layout(px(1180.), widths.into_iter(), |_| px(18.)).0,
            5
        );
    }

    fn account_fixture() -> Account {
        Account {
            provider: Provider::Codex,
            id: "account:fixture".to_owned(),
            label: Some("Alex@example.invalid".to_owned()),
            source: AccountSource::Local,
            status: AccountStatus::Ready,
            updated_at: 1,
            error: None,
        }
    }

    #[test]
    fn concurrent_provider_results_do_not_restore_a_stale_snapshot() {
        let codex = account_fixture();
        let other = Account {
            provider: Provider::Claude,
            ..account_fixture()
        };
        let mut page = ProvidersPage {
            accounts: vec![codex.clone(), other.clone()],
            busy: HashMap::new(),
            loading: false,
            reorder: reorder::Preview::default(),
        };
        page.replace_provider(Provider::Claude, vec![codex.clone()]);
        page.replace_provider(Provider::Codex, vec![other, codex.clone()]);
        assert_eq!(page.accounts, [codex]);
    }

    #[test]
    fn workspace_suffix_is_shown_only_for_shared_emails() {
        let personal = Account {
            label: Some("alex@example.invalid · Personal".to_owned()),
            ..account_fixture()
        };
        let work = Account {
            id: "account:work".to_owned(),
            label: Some("alex@example.invalid · Work".to_owned()),
            ..account_fixture()
        };
        assert_eq!(row_label(&personal, &[&personal]), "alex@example.invalid");
        for account in [&work, &personal] {
            assert_eq!(
                row_label(account, &[&personal, &work]),
                account_label(account)
            );
        }
    }

    #[test]
    fn import_issue_on_a_saved_account_still_reports_no_new_accounts() {
        let report = |existing| ImportReport {
            existing,
            ..ImportReport::default()
        };
        let (title, message) = import_issue(Provider::Grok, &report(1), AccountStatus::Expired);
        assert_eq!(title, "No new Grok accounts found");
        assert_eq!(message, "Open Grok and sign in, then choose Import local.");
        let (title, _) = import_issue(Provider::Grok, &report(0), AccountStatus::Expired);
        assert_eq!(title, "Sign in to Grok again");
    }

    #[test]
    fn unreadable_cursor_sign_in_offers_the_action_available_on_each_screen() {
        let mut account = Account {
            provider: Provider::Cursor,
            status: AccountStatus::InvalidData,
            error: Some("Cursor session has no subject".to_owned()),
            ..account_fixture()
        };
        let (title, instruction) = import_warning(account.provider, account.status);
        assert_eq!(title, "Couldn’t read your Cursor sign-in");
        assert_eq!(instruction, "Sign in to Cursor, then retry Import local.");
        assert_eq!(
            account_detail(&account),
            ("Sign in to Cursor again, then refresh.".to_owned(), None)
        );
        account.source = AccountSource::Connected;
        assert!(needs_reconnect(&account));
        assert_eq!(
            account_detail(&account),
            ("Choose Reconnect to sign in again.".to_owned(), None)
        );
    }

    #[test]
    fn unavailable_provider_does_not_prompt_another_sign_in() {
        for provider in Provider::ALL {
            let (_, instruction) = import_warning(provider, AccountStatus::Unavailable);
            assert_eq!(instruction, "Try again in a few minutes.");
        }
    }

    #[test]
    fn disconnect_is_per_active_account_regardless_of_how_it_signed_in() {
        let mut account = account_fixture();
        for source in [AccountSource::Local, AccountSource::Connected] {
            account.source = source;
            account.status = AccountStatus::Ready;
            assert!(can_disconnect(&account));
            for status in [
                AccountStatus::Missing,
                AccountStatus::Expired,
                AccountStatus::Unauthorized,
                AccountStatus::Unavailable,
                AccountStatus::InvalidData,
                AccountStatus::Imported,
            ] {
                account.status = status;
                assert!(!can_disconnect(&account), "{source:?} {status:?}");
            }
        }
        account.source = AccountSource::Imported;
        account.status = AccountStatus::Ready;
        assert!(!can_disconnect(&account));
    }

    #[test]
    fn provider_actions_keep_local_first_and_respect_single_action_providers() {
        for compact in [true, false] {
            let actions = |provider| {
                provider_buttons(provider, compact)
                    .map(|(action, _)| action)
                    .collect::<Vec<_>>()
            };
            assert_eq!(actions(Provider::Kimi), [ProviderAction::Import]);
            assert_eq!(actions(Provider::Mistral), [ProviderAction::Import]);
            assert_eq!(actions(Provider::GithubCopilot), [ProviderAction::Connect]);
            for provider in Provider::ALL {
                if provider.can_read_local() && provider.can_connect() {
                    assert_eq!(
                        actions(provider),
                        [ProviderAction::Import, ProviderAction::Connect],
                        "{provider:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn old_single_provider_slot_is_history_even_when_it_is_the_only_record() {
        let mut store = SqliteStore::memory().unwrap();
        let account = Account {
            id: "local:codex".to_owned(),
            ..account_fixture()
        };
        let reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at: 1,
            account_label: account.label.clone(),
            plan: None,
            windows: vec![UsageWindow::new("weekly", Some(75), None)],
            note: None,
        };
        store.save(&account, Some(&reading)).unwrap();
        assert_eq!(read_accounts(&store).unwrap(), Vec::<Account>::new());
        store.save(&account_fixture(), None).unwrap();
        assert_eq!(read_accounts(&store).unwrap(), [account_fixture()]);
        assert_eq!(
            store.latest(account.provider, &account.id).unwrap(),
            Some(reading)
        );
    }

    #[test]
    fn tray_skips_expired_sessions_until_reconnected() {
        let mut store = SqliteStore::memory().unwrap();
        let mut account = account_fixture();
        let reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at: 1,
            account_label: None,
            plan: None,
            windows: vec![UsageWindow::new("weekly", Some(75), None)],
            note: None,
        };
        store.save(&account, Some(&reading)).unwrap();
        account.status = AccountStatus::Expired;
        store.save(&account, None).unwrap();
        assert_eq!(read_tray_usage(&store, 42).unwrap(), []);
        assert_eq!(read_accounts(&store).unwrap(), [account.clone()]);

        account.status = AccountStatus::Ready;
        store.save(&account, None).unwrap();
        assert_eq!(read_tray_usage(&store, 42).unwrap(), [(account, reading)]);
    }

    #[test]
    fn tray_lists_accounts_with_a_current_percentage_and_keeps_their_windows() {
        let mut store = SqliteStore::memory().unwrap();
        let account = account_fixture();
        store.save(&account, None).unwrap();
        assert_eq!(read_tray_usage(&store, 42).unwrap(), []);

        let mut reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at: 1,
            account_label: None,
            plan: None,
            windows: vec![],
            note: Some("No usage limits on this plan".to_owned()),
        };
        store.save(&account, Some(&reading)).unwrap();
        assert_eq!(read_tray_usage(&store, 42).unwrap(), []);

        reading.observed_at = 2;
        reading.note = None;
        reading.windows = vec![
            UsageWindow::new("Unknown", None, Some(43)),
            UsageWindow::new("Reset", Some(90), Some(42)),
            UsageWindow::new("Invalid", Some(101), None),
        ];
        store.save(&account, Some(&reading)).unwrap();
        assert_eq!(read_tray_usage(&store, 42).unwrap(), []);

        reading.observed_at = 3;
        let current = UsageWindow::new("Current", Some(0), None);
        reading.windows.push(current.clone());
        store.save(&account, Some(&reading)).unwrap();
        let rows = read_tray_usage(&store, 42).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].1.windows,
            [
                UsageWindow::new("Unknown", None, Some(43)),
                UsageWindow::new("Reset", Some(90), Some(42)),
                current
            ]
        );
        assert_eq!(
            store.latest(account.provider, &account.id).unwrap(),
            Some(reading)
        );
    }

    #[test]
    fn home_keeps_every_account_and_window_the_tray_hides() {
        let mut store = SqliteStore::memory().unwrap();
        let mut account = account_fixture();
        account.status = AccountStatus::Expired;
        let reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at: 1,
            account_label: None,
            plan: None,
            windows: vec![
                UsageWindow::new("5h", None, None),
                UsageWindow::new("Wk", Some(90), Some(1)),
            ],
            note: Some("No usage limits on this plan".to_owned()),
        };
        store.save(&account, Some(&reading)).unwrap();
        assert_eq!(read_tray_usage(&store, 42).unwrap(), []);
        assert_eq!(read_home_usage(&store).unwrap(), [(account, Some(reading))]);
    }

    #[test]
    fn account_list_keeps_failed_state() {
        let mut store = SqliteStore::memory().unwrap();
        let account = account_fixture();
        let reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at: 1,
            account_label: None,
            plan: None,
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
