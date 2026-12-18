use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{ClickEvent, Context, Task, Window, div, prelude::*, px};
use gpui_kit::component::{
    ActiveTheme, IconName, WindowExt, button::Button, notification::Notification,
};
use interquota_core::{Account, Provider, Reading};

use crate::components::{self, home_page::Status};
use crate::preferences::{
    HOME_MAX_COLUMNS, HomeCard, HomeColumnSizes, ProviderOrder, QuotaDisplay, Surface, Views,
};
use crate::providers::{self, AccountUsage, UsageRevision, reorder};
use crate::usage::{self, Overview};

const CARD_WIDTH: f32 = 320.;
const GAP: f32 = 12.;
const SIDEBAR_WIDTH: f32 = 240.;
/// Default time between automatic refreshes of every account.
const REFRESH_INTERVAL: Duration = Duration::from_mins(5);

type Loaded = Result<AccountUsage, String>;

/// Shows the saved usage of every account, one card per account.
pub struct HomePage {
    summary: Loaded,
    loading: bool,
    /// Every account is refreshing after a manual refresh.
    refreshing_all: bool,
    /// Accounts refreshing from their own card.
    refreshing: HashSet<String>,
    /// Accounts toggled away from the saved card details default.
    toggled: HashSet<String>,
    cards_expanded: bool,
    reorder: reorder::Preview,
    /// Refreshes every account on an interval; dropped with the page.
    _auto_refresh: Task<()>,
}

impl HomePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Views>(|_, cx| cx.notify()).detach();
        // Providers changed an account: connected, imported, refreshed or removed.
        cx.observe_global::<UsageRevision>(|_, cx| Self::reload(cx))
            .detach();
        Self::reload(cx);
        let auto_refresh = cx.spawn(async move |page, cx| {
            loop {
                cx.background_executor().timer(REFRESH_INTERVAL).await;
                // Network and storage work stays on a background thread.
                let summary = cx
                    .background_spawn(async { providers::refresh_usage() })
                    .fallible()
                    .await
                    .unwrap_or_else(|| Err("Automatic refresh stopped".to_owned()));
                if page.update(cx, |page, cx| page.apply(summary, cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            summary: Ok(Vec::new()),
            loading: true,
            refreshing_all: false,
            refreshing: HashSet::new(),
            toggled: HashSet::new(),
            cards_expanded: Surface::Home.cards_expanded(cx),
            reorder: reorder::Preview::default(),
            _auto_refresh: auto_refresh,
        }
    }

    /// Reloads saved usage, as Providers may have changed it while Home was hidden.
    pub fn reload(cx: &Context<Self>) {
        let task = cx.background_spawn(async { providers::home_usage() });
        cx.spawn(async move |page, cx| {
            let summary = task
                .fallible()
                .await
                .unwrap_or_else(|| Err("Saved usage stopped loading".to_owned()));
            let _ = page.update(cx, |page, cx| page.apply(summary, cx));
        })
        .detach();
    }

    pub(crate) fn refresh_all(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.refreshing_all {
            return;
        }
        self.refreshing_all = true;
        cx.notify();
        let task = cx.background_spawn(async { providers::refresh_usage() });
        cx.spawn_in(window, async move |page, cx| {
            let summary = task
                .fallible()
                .await
                .unwrap_or_else(|| Err("Refresh stopped".to_owned()));
            let _ = page.update_in(cx, |page, window, cx| {
                page.refreshing_all = false;
                if let Err(error) = &summary {
                    window.push_notification(Notification::error(error.clone()), cx);
                }
                page.apply(summary, cx);
            });
        })
        .detach();
    }

    fn refresh_one(
        &mut self,
        provider: Provider,
        id: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.refreshing.insert(id.clone()) {
            return;
        }
        cx.notify();
        let account = id.clone();
        let task = cx.background_spawn(async move { providers::refresh_one(provider, &account) });
        cx.spawn_in(window, async move |page, cx| {
            let result = task
                .fallible()
                .await
                .unwrap_or_else(|| Err("Refresh stopped".to_owned()));
            let _ = page.update_in(cx, |page, window, cx| {
                page.refreshing.remove(&id);
                let summary = match result {
                    Ok((summary, failure)) => {
                        if let Some(failure) = failure {
                            window.push_notification(Notification::error(failure), cx);
                        }
                        Ok(summary)
                    }
                    Err(error) => {
                        window.push_notification(Notification::error(error.clone()), cx);
                        Err(error)
                    }
                };
                page.apply(summary, cx);
            });
        })
        .detach();
    }

    fn apply(&mut self, summary: Loaded, cx: &mut Context<Self>) {
        if let Err(error) = &summary {
            tracing::error!(%error, "Could not read saved usage");
        }
        let rows = summary.as_deref().unwrap_or_default();
        self.toggled
            .retain(|id| rows.iter().any(|(account, _)| &account.id == id));
        self.summary = summary;
        self.loading = false;
        cx.notify();
    }

    fn card(
        &self,
        account: &Account,
        reading: Option<&Reading>,
        display: QuotaDisplay,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let id = account.id.clone();
        let toggle = cx.listener(move |page: &mut Self, _: &ClickEvent, _, cx| {
            if !page.toggled.remove(&id) {
                page.toggled.insert(id.clone());
            }
            cx.notify();
        });
        let provider = account.provider;
        let id = account.id.clone();
        let refreshing = self.refreshing_all || self.refreshing.contains(&id);
        let refresh = Button::new(gpui::SharedString::from(format!("refresh-{id}")))
            .icon(IconName::RefreshCw)
            .label("Refresh")
            .tooltip("Refresh this account")
            .loading(refreshing)
            .cursor_pointer()
            .on_click(cx.listener(move |page, _: &ClickEvent, window, cx| {
                page.refresh_one(provider, id.clone(), window, cx);
            }));
        let expanded = self.cards_expanded != self.toggled.contains(&account.id);
        div()
            .id(gpui::SharedString::from(account.id.clone()))
            .child(usage::card(
                account, reading, display, expanded, toggle, refresh, cx,
            ))
            .into_any_element()
    }

    /// The Left/Used switch and the refresh button on the right of the title.
    fn actions(&self, cx: &Context<Self>) -> gpui::AnyElement {
        let page = cx.weak_entity();
        components::home_actions::render(
            Surface::Home.display(cx) == QuotaDisplay::Used,
            self.refreshing_all,
            move |action, _, window, cx| match action {
                "toggleUsed" => {
                    let display = match Surface::Home.display(cx) {
                        QuotaDisplay::Left => QuotaDisplay::Used,
                        QuotaDisplay::Used => QuotaDisplay::Left,
                    };
                    Surface::Home.set_display(display, cx);
                }
                "refreshAll" => {
                    page.update(cx, |page, cx| page.refresh_all(window, cx))
                        .ok();
                }
                _ => {}
            },
        )
    }

    fn render_cards(
        &self,
        rows: &[&(Account, Option<Reading>)],
        display: QuotaDisplay,
        layout: &Rc<HomeLayout>,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        components::home_grid::render(layout.columns[..layout.count].iter().enumerate().map(
            |(column, home_cards)| {
                let cards = home_cards.iter().map(|home_card| {
                    let (account, reading) = rows
                        .iter()
                        .find(|(account, _)| home_card.matches(account))
                        .expect("Home layout cards come from the current accounts");
                    self.card(account, reading.as_ref(), display, cx)
                });
                let layout = Rc::clone(layout);
                let tail = if home_cards.is_empty() {
                    CARD_WIDTH / 2.
                } else {
                    GAP * 4.
                };
                self.reorder.column(
                    column,
                    cards,
                    px(GAP),
                    px(tail),
                    move |source, slot, window, cx| {
                        if let reorder::DraggedItem::Account { provider, id } = source {
                            let source = HomeCard {
                                provider,
                                account_id: id,
                            };
                            layout.drop_card(&source, column, slot, window, cx);
                        }
                    },
                    cx,
                )
            },
        ))
    }
}

impl HomeCard {
    fn matches(&self, account: &Account) -> bool {
        account.provider.eq(&self.provider) && account.id.eq(&self.account_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HomeLayout {
    columns: [Vec<HomeCard>; HOME_MAX_COLUMNS],
    count: usize,
}

impl HomeLayout {
    fn position(&self, card: &HomeCard) -> Option<(usize, usize)> {
        self.columns.iter().enumerate().find_map(|(column, cards)| {
            cards
                .iter()
                .position(|candidate| candidate == card)
                .map(|row| (column, row))
        })
    }

    fn drop_card(
        &self,
        card: &HomeCard,
        column: usize,
        slot: usize,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let Some((from_column, from_row)) = self.position(card) else {
            tracing::warn!(
                provider = card.provider.slug(),
                "Cannot move a missing Home card"
            );
            return;
        };
        let next = self.moved(card, column, slot);
        if next == *self {
            return;
        }
        if let Err(error) =
            Views::set_home_layout(next.count, next.sizes(), &next.reading_order(), cx)
        {
            tracing::error!(%error, "Could not save Home layout");
            window.push_notification(
                Notification::error(format!("Could not save Home layout: {error}")),
                cx,
            );
            return;
        }
        let (to_column, to_row) = next.position(card).expect("the moved card was inserted");
        tracing::info!(
            provider = card.provider.slug(),
            from_column = from_column + 1,
            from_row = from_row + 1,
            to_column = to_column + 1,
            to_row = to_row + 1,
            "Moved Home card"
        );
    }

    fn new(
        cards: &[HomeCard],
        count: usize,
        sizes: Option<HomeColumnSizes>,
        saved_order: Option<&[HomeCard]>,
    ) -> Self {
        let mut ordered = Vec::with_capacity(cards.len());
        if let Some(saved_order) = saved_order {
            for card in saved_order {
                if cards.contains(card) && !ordered.contains(card) {
                    ordered.push(card.clone());
                }
            }
        }
        for card in cards {
            if !ordered.contains(card) {
                ordered.push(card.clone());
            }
        }
        let mut layout = Self {
            columns: Default::default(),
            count,
        };
        let mut sizes = sizes.unwrap_or_else(|| {
            std::array::from_fn(|column| {
                if column < count && column < ordered.len() {
                    ordered.len().saturating_sub(column).div_ceil(count)
                } else {
                    0
                }
            })
        });
        let total: usize = sizes[..count].iter().sum();
        for _ in total..ordered.len() {
            if let Some(shortest) = sizes[..count].iter_mut().min_by_key(|size| **size) {
                *shortest += 1;
            }
        }
        for _ in ordered.len()..total {
            if let Some(longest) = sizes[..count].iter_mut().max_by_key(|size| **size) {
                *longest -= 1;
            }
        }
        // Fill only the occupied slots, still reading left to right, row by row.
        let mut cards = ordered.into_iter();
        for row in 0..sizes[..count].iter().copied().max().unwrap_or_default() {
            for (column, &size) in layout.columns[..count].iter_mut().zip(&sizes[..count]) {
                if row < size {
                    column.extend(cards.next());
                }
            }
        }
        layout
    }

    fn sizes(&self) -> HomeColumnSizes {
        self.columns.each_ref().map(Vec::len)
    }

    fn reading_order(&self) -> Vec<HomeCard> {
        let rows = self.columns.iter().map(Vec::len).max().unwrap_or_default();
        (0..rows)
            .flat_map(|row| {
                self.columns
                    .iter()
                    .filter_map(move |column| column.get(row).cloned())
            })
            .collect()
    }

    fn moved(&self, source: &HomeCard, column: usize, slot: usize) -> Self {
        let mut next = self.clone();
        let removed_before_slot = self.columns[column][..slot].contains(source);
        for column in &mut next.columns {
            column.retain(|card| card != source);
        }
        next.columns[column].insert(slot - usize::from(removed_before_slot), source.clone());
        next
    }
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards_expanded = Surface::Home.cards_expanded(cx);
        if cards_expanded != self.cards_expanded {
            self.cards_expanded = cards_expanded;
            self.toggled.clear();
        }
        let theme = cx.theme();
        let display = Surface::Home.display(cx);
        let rows = self.summary.as_deref().unwrap_or_default();
        let order = ProviderOrder::current(cx);
        let mut rows: Vec<_> = rows.iter().collect();
        rows.sort_by_key(|(account, _)| order.rank(account.provider));
        let cards: Vec<_> = rows
            .iter()
            .map(|(account, _)| HomeCard {
                provider: account.provider,
                account_id: account.id.clone(),
            })
            .collect();
        let overview = Overview::of(
            rows.iter()
                .filter_map(|(account, reading)| Some((account, reading.as_ref()?))),
            Surface::Home.order(cx),
            order,
        );
        // The page pads 24px on each side, the sidebar sits beside the cards and
        // the scroll area keeps 12px for its bar.
        let width = f32::from(window.viewport_size().width) - 60. - SIDEBAR_WIDTH - GAP;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the column count is a small positive whole number"
        )]
        let columns =
            (((width + GAP) / (CARD_WIDTH + GAP)).floor().max(1.) as usize).min(HOME_MAX_COLUMNS);
        let layout = Rc::new(HomeLayout::new(
            &cards,
            columns,
            Views::home_columns(columns, cx),
            Views::home_cards(cx).as_deref(),
        ));
        let grid = self.render_cards(&rows, display, &layout, cx);
        let sidebar = components::scroll("home-overview", overview.sidebar(display, cx));
        let cards = components::scroll("home-list", grid);
        let status = if self.loading {
            Status::Loading
        } else if self.summary.is_err() {
            Status::Failed
        } else if rows.is_empty() {
            Status::Empty
        } else {
            Status::Ready
        };
        let dark = theme.is_dark();
        let header = components::page_header::render(
            dark,
            "Home",
            "Saved usage for each account.",
            [self.actions(cx)],
        );
        components::home_page::render(dark, status, header, sidebar, cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards() -> Vec<HomeCard> {
        ProviderOrder::default()
            .providers()
            .into_iter()
            .enumerate()
            .map(|(index, provider)| HomeCard {
                provider,
                account_id: format!("account-{index}"),
            })
            .collect()
    }

    #[test]
    fn empty_and_uneven_columns_keep_left_to_right_order() {
        let cards = cards();
        let left = cards.len().div_ceil(2);
        let right = cards.len() / 2;
        let layout = HomeLayout::new(&cards, 3, Some([left, 0, right]), None);
        let expected: Vec<_> = cards.iter().step_by(2).cloned().collect();
        assert_eq!(layout.columns[0], expected);
        assert_eq!(layout.columns[1], []);
        assert_eq!(layout.reading_order(), cards);
    }

    #[test]
    fn drops_can_stack_every_card_in_one_column_or_move_to_an_empty_column() {
        let cards = cards();
        let total = cards.len();
        let mut layout = HomeLayout::new(&cards, 3, Some([total, 0, 0]), None);
        assert_eq!(layout.sizes(), [total, 0, 0]);
        let last = &cards[total - 1];
        layout = layout.moved(last, 1, 0);
        assert_eq!(layout.sizes(), [total - 1, 1, 0]);
        assert_eq!(layout.reading_order()[1], last.clone());
        let order = layout.reading_order();
        assert_eq!(
            HomeLayout::new(&order, 3, Some(layout.sizes()), Some(&order)),
            layout
        );
    }

    #[test]
    fn unsaved_column_sizes_balance_cards_and_keep_their_order() {
        let cards = cards();
        let total = cards.len();
        let stacked = HomeLayout::new(&cards, 3, Some([total, 0, 0]), None);
        let order = stacked.reading_order();
        let balanced = HomeLayout::new(&cards, 3, None, Some(&order));
        assert_eq!(
            balanced.sizes(),
            [total.div_ceil(3), (total + 1) / 3, total / 3]
        );
        assert_eq!(balanced.reading_order(), order);
    }

    #[test]
    fn drops_can_insert_below_the_third_card() {
        let cards = cards();
        let left = cards.len() - 4;
        let layout = HomeLayout::new(&cards, 3, Some([left, 2, 2]), None);
        let source = layout.columns[2][0].clone();
        let anchor = layout.columns[0][3].clone();
        let next = layout.moved(&source, 0, 4);
        assert_eq!(next.columns[0][3..5], [anchor, source]);
        assert_eq!(next.sizes(), [left + 1, 2, 1]);
    }

    #[test]
    fn same_column_drops_adjust_the_slot_after_removing_the_source() {
        let cards = cards();
        let layout = HomeLayout::new(&cards[..4], 1, None, None);
        assert_eq!(
            layout.moved(&cards[0], 0, 2).columns[0],
            [
                cards[1].clone(),
                cards[0].clone(),
                cards[2].clone(),
                cards[3].clone()
            ]
        );
        assert_eq!(
            layout.moved(&cards[3], 0, 2).columns[0],
            [
                cards[0].clone(),
                cards[1].clone(),
                cards[3].clone(),
                cards[2].clone()
            ]
        );
    }

    #[test]
    fn moving_one_account_does_not_move_another_account_from_its_provider() {
        let cards = [
            HomeCard {
                provider: Provider::Codex,
                account_id: "codex-work".to_owned(),
            },
            HomeCard {
                provider: Provider::Codex,
                account_id: "codex-personal".to_owned(),
            },
            HomeCard {
                provider: Provider::Claude,
                account_id: "claude".to_owned(),
            },
        ];
        let layout = HomeLayout::new(&cards, 1, None, None);
        let moved = layout.moved(&cards[0], 0, 3);
        assert_eq!(
            moved.columns[0],
            [cards[1].clone(), cards[2].clone(), cards[0].clone()]
        );
    }
}
