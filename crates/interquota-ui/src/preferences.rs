//! App preferences saved as one small text file each, like the theme.

use std::{fs, io, path::PathBuf};

use interquota_core::Provider;

use crate::providers::name;

const PROVIDER_ORDER_FILE: &str = "provider-order";
const HOME_COLUMNS_PREFIX: &str = "home-columns";
const HOME_CARD_PREFIX: &str = "home-card";
/// Maximum home-grid columns.
pub const HOME_MAX_COLUMNS: usize = 3;
/// Card counts per home column (not relative widths).
pub type HomeColumnSizes = [usize; HOME_MAX_COLUMNS];

/// Saved home-card placement.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct HomeCard {
    pub provider: Provider,
    pub account_id: String,
}

fn path(file: &str) -> Option<PathBuf> {
    dirs::config_dir().map(|path| path.join("InterQuota").join(file))
}

fn read(file: &str) -> Option<String> {
    fs::read_to_string(path(file)?).ok()
}

fn write(file: &str, value: &str) {
    if let Err(error) = save(file, value) {
        tracing::warn!(%error, file, "Could not save a preference");
    }
}

fn save(file: &str, value: &str) -> io::Result<()> {
    let path = path(file).ok_or_else(|| io::Error::other("No configuration directory"))?;
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, value))
}

/// Saved provider card order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderOrder([Provider; Provider::ALL.len()]);

impl Default for ProviderOrder {
    fn default() -> Self {
        let mut providers = Provider::ALL;
        providers.sort_by_key(|provider| name(*provider).to_ascii_lowercase());
        Self(providers)
    }
}

impl ProviderOrder {
    fn parse(text: &str) -> Self {
        let mut order = Self::default();
        let mut count = 0;
        for slug in text.split_whitespace() {
            if let Some(position) = order.0[count..].iter().position(|p| p.slug() == slug) {
                order.0[count..=count + position].rotate_right(1);
                count += 1;
            } else {
                tracing::warn!(
                    slug,
                    "Ignoring an unknown or duplicate provider in the saved order"
                );
            }
        }
        order
    }

    fn serialized(self) -> String {
        self.0.map(Provider::slug).join("\n")
    }

    pub fn current(cx: &gpui::App) -> Self {
        Views::current(cx).layout.order
    }

    pub const fn providers(self) -> [Provider; Provider::ALL.len()] {
        self.0
    }

    pub fn rank(self, provider: Provider) -> usize {
        self.0
            .iter()
            .position(|&p| p == provider)
            .expect("all providers are present")
    }

    fn moved(mut self, source: Provider, target: Provider) -> Self {
        let from = self.rank(source);
        let to = self.rank(target);
        if from < to {
            self.0[from..=to].rotate_left(1);
        } else {
            self.0[to..=from].rotate_right(1);
        }
        self
    }

    pub fn move_provider(source: Provider, slot: usize, cx: &mut gpui::App) -> io::Result<()> {
        let mut views = Views::current(cx);
        let order = views.layout.order;
        let from = order.rank(source);
        let index = slot - usize::from(from < slot);
        let moved = order.moved(source, order.0[index]);
        if moved != order {
            views.layout.order = moved;
            views.layout.home_cards = None;
            views.save_layout(cx)?;
            tracing::info!(
                provider = source.slug(),
                from_position = from + 1,
                to_position = index + 1,
                "Moved provider"
            );
        }
        Ok(())
    }

    fn reordered_visible(mut self, visible: &[Provider]) -> Self {
        let mut reordered = visible.iter().copied();
        for provider in &mut self.0 {
            if visible.contains(provider) {
                *provider = reordered
                    .next()
                    .expect("one replacement per visible provider");
            }
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ProviderLayout {
    order: ProviderOrder,
    columns: [Option<HomeColumnSizes>; HOME_MAX_COLUMNS],
    home_cards: Option<Vec<HomeCard>>,
}

impl ProviderLayout {
    fn reset_order(&mut self) {
        self.order = ProviderOrder::default();
        self.home_cards = None;
    }

    const fn reset_home_columns(&mut self) {
        self.columns = [None; HOME_MAX_COLUMNS];
    }

    fn saved() -> Self {
        let Some(path) = path(PROVIDER_ORDER_FILE) else {
            tracing::warn!("No configuration directory for provider order");
            return Self::default();
        };
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                tracing::warn!(%error, "Could not read the provider order");
                Self::default()
            }
        }
    }

    fn parse(text: &str) -> Self {
        let (sizes, remaining): (Vec<_>, Vec<_>) = text
            .lines()
            .partition(|line| line.starts_with(HOME_COLUMNS_PREFIX));
        let (cards, slugs): (Vec<_>, Vec<_>) = remaining
            .into_iter()
            .partition(|line| line.starts_with(HOME_CARD_PREFIX));
        let mut layout = Self {
            order: ProviderOrder::parse(&slugs.join("\n")),
            home_cards: (!cards.is_empty()).then(|| {
                cards
                    .into_iter()
                    .filter_map(|line| {
                        let mut parts = line.split_whitespace();
                        let _ = parts.next();
                        let provider = parts
                            .next()
                            .and_then(|slug| Provider::ALL.into_iter().find(|p| p.slug() == slug));
                        let account_id = parts.next();
                        if let (Some(provider), Some(account_id), None) =
                            (provider, account_id, parts.next())
                        {
                            Some(HomeCard {
                                provider,
                                account_id: account_id.to_owned(),
                            })
                        } else {
                            tracing::warn!("Ignoring invalid saved Home card order entry");
                            None
                        }
                    })
                    .fold(Vec::new(), |mut cards, card| {
                        if !cards.contains(&card) {
                            cards.push(card);
                        }
                        cards
                    })
            }),
            ..Self::default()
        };
        for line in sizes {
            let values = line
                .split_whitespace()
                .skip(1)
                .map(str::parse::<usize>)
                .collect::<Result<Vec<_>, _>>();
            let max_cards = layout
                .home_cards
                .as_ref()
                .map_or(Provider::ALL.len(), Vec::len);
            if let Ok(values) = values
                && (2..=HOME_MAX_COLUMNS).contains(&values.len())
                && values.iter().all(|&value| value <= max_cards)
                && values.iter().sum::<usize>() <= max_cards
            {
                let mut sizes = [0; HOME_MAX_COLUMNS];
                sizes[..values.len()].copy_from_slice(&values);
                layout.columns[values.len() - 1] = Some(sizes);
            } else {
                tracing::warn!("Ignoring invalid saved Home column sizes");
            }
        }
        layout
    }

    fn serialized(&self) -> String {
        use std::fmt::Write as _;

        let mut text = self.order.serialized();
        for (index, sizes) in self.columns.iter().copied().enumerate() {
            if let Some(sizes) = sizes {
                text.push('\n');
                text.push_str(HOME_COLUMNS_PREFIX);
                for size in &sizes[..=index] {
                    write!(text, " {size}").expect("writing to a String cannot fail");
                }
            }
        }
        if let Some(cards) = &self.home_cards {
            for card in cards {
                write!(
                    text,
                    "\n{HOME_CARD_PREFIX} {} {}",
                    card.provider.slug(),
                    card.account_id
                )
                .expect("writing to a String cannot fail");
            }
        }
        text
    }
}

/// Saved order of the overview gauges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewOrder {
    #[default]
    LowestFirst,
    HighestFirst,
    WindowOrder,
}

impl OverviewOrder {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::LowestFirst => "lowest",
            Self::HighestFirst => "highest",
            Self::WindowOrder => "window",
        }
    }

    pub(crate) fn parse(text: &str) -> Self {
        match text.trim() {
            "highest" => Self::HighestFirst,
            "window" => Self::WindowOrder,
            _ => Self::LowestFirst,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::LowestFirst => Self::HighestFirst,
            Self::HighestFirst => Self::WindowOrder,
            Self::WindowOrder => Self::LowestFirst,
        }
    }

    pub fn label(self, display: QuotaDisplay, providers: ProviderOrder) -> &'static str {
        match (self, display) {
            (Self::LowestFirst, QuotaDisplay::Left) => "Least remaining first",
            (Self::HighestFirst, QuotaDisplay::Left) => "Most remaining first",
            (Self::LowestFirst, QuotaDisplay::Used) => "Most used first",
            (Self::HighestFirst, QuotaDisplay::Used) => "Least used first",
            (Self::WindowOrder, _) if providers == ProviderOrder::default() => "A–Z",
            (Self::WindowOrder, _) => "Custom order",
        }
    }
}

/// Whether quotas show the remaining or the used share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuotaDisplay {
    #[default]
    Left,
    Used,
}

impl QuotaDisplay {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Used => "used",
        }
    }

    pub(crate) fn parse(text: &str) -> Self {
        match text.trim() {
            "used" => Self::Used,
            _ => Self::Left,
        }
    }

    /// The displayed percentage for a remaining percentage.
    pub(crate) const fn shown(self, remaining: u8) -> u8 {
        match self {
            Self::Left => remaining,
            Self::Used => 100u8.saturating_sub(remaining),
        }
    }
}

/// A place that shows quotas with its own display and overview order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Tray,
    Home,
}

impl Surface {
    /// The display, order and card expansion files; the tray keeps the original names.
    const fn files(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Tray => ("quota-display", "overview-order", "tray-cards-expanded"),
            Self::Home => (
                "home-quota-display",
                "home-overview-order",
                "home-cards-expanded",
            ),
        }
    }

    fn saved(self) -> Choices {
        let (display, order, expanded) = self.files();
        let default_order = match self {
            Self::Home => OverviewOrder::WindowOrder,
            Self::Tray => OverviewOrder::LowestFirst,
        };
        Choices {
            display: read(display)
                .map_or_else(QuotaDisplay::default, |text| QuotaDisplay::parse(&text)),
            order: read(order).map_or(default_order, |text| OverviewOrder::parse(&text)),
            cards_expanded: read(expanded).is_some_and(|text| text.trim() == "true"),
        }
    }

    fn choices(self, cx: &gpui::App) -> Choices {
        let views = Views::current(cx);
        match self {
            Self::Tray => views.tray,
            Self::Home => views.home,
        }
    }

    pub fn display(self, cx: &gpui::App) -> QuotaDisplay {
        self.choices(cx).display
    }

    pub fn order(self, cx: &gpui::App) -> OverviewOrder {
        self.choices(cx).order
    }

    /// Whether account cards open with their details shown.
    pub fn cards_expanded(self, cx: &gpui::App) -> bool {
        self.choices(cx).cards_expanded
    }

    pub fn toggle_cards_expanded(self, cx: &mut gpui::App) {
        let expanded = !self.cards_expanded(cx);
        write(self.files().2, if expanded { "true" } else { "false" });
        tracing::info!(
            surface = self.slug(),
            expanded,
            "Changed card details default"
        );
        self.update(cx, |choices| choices.cards_expanded = expanded);
    }

    /// Saves the choice and tells open views, like the menu, that it changed.
    pub fn set_display(self, display: QuotaDisplay, cx: &mut gpui::App) {
        if self.display(cx) != display {
            let name = display.name();
            tracing::info!(
                surface = self.slug(),
                display = name,
                "Changed quota display"
            );
        }
        write(self.files().0, display.name());
        self.update(cx, |choices| choices.display = display);
    }

    pub fn set_order(self, order: OverviewOrder, cx: &mut gpui::App) {
        if self.order(cx) != order {
            tracing::info!(
                surface = self.slug(),
                order = order.name(),
                "Changed overview order"
            );
        }
        write(self.files().1, order.name());
        self.update(cx, |choices| choices.order = order);
    }

    const fn slug(self) -> &'static str {
        match self {
            Self::Tray => "tray",
            Self::Home => "home",
        }
    }

    fn update(self, cx: &mut gpui::App, change: impl FnOnce(&mut Choices)) {
        let mut views = Views::current(cx);
        change(match self {
            Self::Tray => &mut views.tray,
            Self::Home => &mut views.home,
        });
        cx.set_global(views);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Choices {
    display: QuotaDisplay,
    order: OverviewOrder,
    cards_expanded: bool,
}

/// Desktop preference section id.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DesktopSection {
    Clock,
    Header,
    Footer,
}

impl DesktopSection {
    const ALL: [Self; 3] = [Self::Clock, Self::Header, Self::Footer];

    const fn file(self) -> &'static str {
        match self {
            Self::Clock => "show-clock",
            Self::Header => "show-header",
            Self::Footer => "show-footer",
        }
    }

    fn saved(self) -> bool {
        let file = self.file();
        let Some(path) = path(file) else {
            tracing::warn!(file, "No configuration directory for desktop visibility");
            return true;
        };
        match fs::read_to_string(path) {
            Ok(text) => text.trim().parse().unwrap_or_else(|error| {
                tracing::warn!(file, %error, "Ignoring invalid desktop visibility preference");
                true
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            Err(error) => {
                tracing::warn!(file, %error, "Could not read desktop visibility preference");
                true
            }
        }
    }

    pub fn visible(self, cx: &gpui::App) -> bool {
        cx.try_global::<Views>()
            .map_or_else(|| self.saved(), |views| views.sections[self as usize])
    }

    pub fn toggle(self, cx: &mut gpui::App) -> io::Result<()> {
        let mut views = Views::current(cx);
        let visible = &mut views.sections[self as usize];
        *visible = !*visible;
        save(self.file(), if *visible { "true" } else { "false" })?;
        tracing::info!(
            section = self.file().trim_start_matches("show-"),
            visible = *visible,
            "Changed desktop section visibility"
        );
        cx.set_global(views);
        Ok(())
    }
}

/// The desktop display choices and the shared provider order.
#[derive(Clone, Debug)]
pub struct Views {
    tray: Choices,
    home: Choices,
    layout: ProviderLayout,
    sections: [bool; DesktopSection::ALL.len()],
}

impl Views {
    pub fn init(cx: &mut gpui::App) {
        cx.set_global(Self::saved());
    }

    fn saved() -> Self {
        Self {
            tray: Surface::Tray.saved(),
            home: Surface::Home.saved(),
            layout: ProviderLayout::saved(),
            sections: DesktopSection::ALL.map(DesktopSection::saved),
        }
    }

    fn current(cx: &gpui::App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_else(Self::saved)
    }

    pub fn home_columns(count: usize, cx: &gpui::App) -> Option<HomeColumnSizes> {
        Self::current(cx).layout.columns[count - 1]
    }

    pub fn home_cards(cx: &gpui::App) -> Option<Vec<HomeCard>> {
        Self::current(cx).layout.home_cards
    }

    pub fn reset_order(cx: &mut gpui::App) -> io::Result<()> {
        let mut views = Self::current(cx);
        views.layout.reset_order();
        views.save_layout(cx)?;
        tracing::info!("Reset provider order to A–Z");
        Ok(())
    }

    pub fn reset_home_columns(cx: &mut gpui::App) -> io::Result<()> {
        let mut views = Self::current(cx);
        if views.layout.columns.iter().any(Option::is_some) {
            views.layout.reset_home_columns();
            views.save_layout(cx)?;
            tracing::info!("Reset Home columns");
        }
        Ok(())
    }

    pub fn set_home_layout(
        count: usize,
        sizes: HomeColumnSizes,
        cards: &[HomeCard],
        cx: &mut gpui::App,
    ) -> io::Result<()> {
        let mut views = Self::current(cx);
        let mut providers = Vec::new();
        for card in cards {
            if !providers.contains(&card.provider) {
                providers.push(card.provider);
            }
        }
        views.layout.order = views.layout.order.reordered_visible(&providers);
        views.layout.home_cards = Some(cards.to_vec());
        if count > 1 {
            views.layout.columns[count - 1] = Some(sizes);
        }
        views.save_layout(cx)
    }

    fn save_layout(self, cx: &mut gpui::App) -> io::Result<()> {
        if self.layout != Self::current(cx).layout {
            save(PROVIDER_ORDER_FILE, &self.layout.serialized())?;
            cx.set_global(self);
        }
        Ok(())
    }
}

impl gpui::Global for Views {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_layout_keeps_legacy_order_and_round_trips_uneven_columns() {
        let layout = ProviderLayout::parse("codex\nclaude");
        assert_eq!(
            layout.order.providers()[..2],
            [Provider::Codex, Provider::Claude]
        );
        assert_eq!(layout.columns, [None; HOME_MAX_COLUMNS]);
        let layout = ProviderLayout {
            columns: [None, Some([5, 4, 0]), Some([6, 0, 3])],
            ..layout
        };
        assert_eq!(ProviderLayout::parse(&layout.serialized()), layout);
    }

    #[test]
    fn provider_layout_round_trips_individual_home_accounts() {
        let layout = ProviderLayout {
            columns: [None, Some([2, 0, 0]), None],
            home_cards: Some(vec![
                HomeCard {
                    provider: Provider::Codex,
                    account_id: "codex-work".to_owned(),
                },
                HomeCard {
                    provider: Provider::Codex,
                    account_id: "codex-personal".to_owned(),
                },
            ]),
            ..ProviderLayout::default()
        };
        assert_eq!(ProviderLayout::parse(&layout.serialized()), layout);
    }

    #[test]
    fn resetting_order_clears_custom_card_order_but_keeps_column_sizes() {
        let mut layout =
            ProviderLayout::parse("codex\nhome-columns 1 0\nhome-card codex account:work");
        layout.reset_order();

        assert_eq!(layout.order, ProviderOrder::default());
        assert_eq!(layout.home_cards, None);
        assert_eq!(layout.columns[1], Some([1, 0, 0]));
    }

    #[test]
    fn resetting_home_columns_clears_all_saved_sizes_but_keeps_order() {
        let mut layout = ProviderLayout::parse(
            "codex\nhome-columns 1 0\nhome-columns 0 1 0\nhome-card codex account:work",
        );
        let original = layout.clone();
        layout.reset_home_columns();
        let restored = ProviderLayout::parse(&layout.serialized());

        assert_eq!(restored.columns, [None; HOME_MAX_COLUMNS]);
        assert_eq!(restored.order, original.order);
        assert_eq!(restored.home_cards, original.home_cards);
    }

    #[test]
    fn provider_order_defaults_to_display_names_a_to_z() {
        assert!(ProviderOrder::default().providers().windows(2).all(|pair| {
            name(pair[0]).to_ascii_lowercase() < name(pair[1]).to_ascii_lowercase()
        }));
    }

    #[test]
    fn moving_a_provider_persists_its_target_position_without_swapping() {
        let alphabetical = ProviderOrder::default();
        let custom = alphabetical.moved(Provider::Antigravity, Provider::Codex);
        assert_eq!(
            custom.providers()[..3],
            [Provider::Claude, Provider::Codex, Provider::Antigravity]
        );
        assert_eq!(ProviderOrder::parse(&custom.serialized()), custom);
        assert_eq!(
            custom.moved(Provider::Antigravity, Provider::Claude),
            alphabetical
        );
        assert_eq!(custom.moved(Provider::Codex, Provider::Codex), custom);
        assert_eq!(
            OverviewOrder::WindowOrder.label(QuotaDisplay::Left, custom),
            "Custom order"
        );
    }

    #[test]
    fn saved_order_ignores_duplicates_and_appends_unlisted_providers_alphabetically() {
        let order = ProviderOrder::parse("kimi unknown kimi claude");
        assert_eq!(
            order.providers()[..3],
            [Provider::Kimi, Provider::Claude, Provider::Antigravity]
        );
        assert!(
            order.providers()[2..]
                .windows(2)
                .all(|pair| name(pair[0]) < name(pair[1]))
        );
    }

    #[test]
    fn overview_order_cycles_through_all_three_choices() {
        let first = OverviewOrder::LowestFirst;
        let second = first.next();
        let third = second.next();
        assert_eq!(second, OverviewOrder::HighestFirst);
        assert_eq!(third, OverviewOrder::WindowOrder);
        assert_eq!(third.next(), first);
    }

    #[test]
    fn preferences_parse_their_saved_names_and_default_unknown_values() {
        for order in [
            OverviewOrder::LowestFirst,
            OverviewOrder::HighestFirst,
            OverviewOrder::WindowOrder,
        ] {
            assert_eq!(OverviewOrder::parse(order.name()), order);
        }
        assert_eq!(OverviewOrder::parse("unknown"), OverviewOrder::LowestFirst);
        for display in [QuotaDisplay::Left, QuotaDisplay::Used] {
            assert_eq!(QuotaDisplay::parse(display.name()), display);
        }
        assert_eq!(QuotaDisplay::parse("unknown"), QuotaDisplay::Left);
        assert_eq!(QuotaDisplay::Used.shown(97), 3);
        assert_eq!(QuotaDisplay::Left.shown(97), 97);
    }
}
