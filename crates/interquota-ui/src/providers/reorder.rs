use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{
    AnyElement, App, Context, CursorStyle, Div, IntoElement, Pixels, Point, Render, SharedString,
    Window, div, prelude::*, px, svg,
};
use gpui_kit::component::ActiveTheme;
use interquota_core::{Account, Provider};

use super::{name, provider_icon};

/// Item currently dragged in the reorder UI.
#[derive(Clone)]
pub enum DraggedItem {
    Provider(Provider),
    Account { provider: Provider, id: String },
}

impl DraggedItem {
    const fn provider(&self) -> Provider {
        match self {
            Self::Provider(provider) | Self::Account { provider, .. } => *provider,
        }
    }
}

struct DragLabel {
    provider: Provider,
    offset: Point<Pixels>,
}

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().child(
            div()
                .relative()
                .left(self.offset.x + px(12.))
                .top(self.offset.y + px(12.))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(theme.primary)
                .bg(theme.background)
                .text_color(theme.foreground)
                .shadow_md()
                .child(provider_icon(self.provider, 26., cx))
                .child(name(self.provider)),
        )
    }
}

/// Renders the drag grip icon.
pub fn grip_icon(provider: Provider, size: f32, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .relative()
        .flex_shrink_0()
        .child(provider_icon(provider, size, cx))
        .child(
            div()
                .absolute()
                .right_0()
                .bottom_0()
                .p(px(2.))
                .rounded_sm()
                .bg(theme.background)
                .child(
                    svg()
                        .data(
                            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path fill="black" d="M1 0h2v2H1zm4 0h2v2H5zM1 3h2v2H1zm4 0h2v2H5zM1 6h2v2H1zm4 0h2v2H5z"/></svg>"#,
                        )
                        .size(px(8.))
                        .text_color(theme.foreground),
                ),
        )
}

/// Drag handle for a provider card.
pub fn handle(provider: Provider, content: Div) -> impl IntoElement {
    content
        .id("reorder-handle")
        .cursor(CursorStyle::OpenHand)
        .on_drag(DraggedItem::Provider(provider), |drag, offset, _, cx| {
            cx.new(|_| DragLabel {
                provider: drag.provider(),
                offset,
            })
        })
}

/// Drag handle for a home account card.
pub fn account_handle(account: &Account, content: Div) -> impl IntoElement {
    content
        .id("reorder-handle")
        .cursor(CursorStyle::OpenHand)
        .on_drag(
            DraggedItem::Account {
                provider: account.provider,
                id: account.id.clone(),
            },
            |drag, offset, _, cx| {
                cx.new(|_| DragLabel {
                    provider: drag.provider(),
                    offset,
                })
            },
        )
}

/// Live reorder preview state.
#[derive(Clone, Default)]
pub struct Preview(Rc<Cell<Option<(usize, usize)>>>);

impl Preview {
    pub fn column(
        &self,
        column: usize,
        cards: impl IntoIterator<Item = AnyElement>,
        spacing: Pixels,
        tail: Pixels,
        on_drop: impl Fn(DraggedItem, usize, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let active = cx.has_active_drag();
        if !active {
            self.0.set(None);
        }
        let shown_slot = self
            .0
            .get()
            .filter(|&(hovered, _)| hovered == column)
            .map(|(_, slot)| slot);
        let cards: Vec<_> = cards.into_iter().collect();
        let len = cards.len();
        let preview = self.0.clone();
        let geometry = Rc::new(RefCell::new((Vec::<Pixels>::new(), None)));
        let slot = |index| {
            let selected = shown_slot == Some(index);
            let base = if index > 0 && index < len {
                spacing
            } else {
                px(0.)
            };
            div()
                .flex_shrink_0()
                .h(base + if selected { px(16.) } else { px(0.) })
                .flex()
                .items_center()
                .px_2()
                .when(selected, |gap| {
                    gap.child(
                        div()
                            .w_full()
                            .h(px(3.))
                            .rounded_full()
                            .bg(cx.theme().primary),
                    )
                })
        };
        div()
            .on_children_prepainted({
                let geometry = geometry.clone();
                move |bounds, window, _| {
                    let mut geometry = geometry.borrow_mut();
                    geometry.0.clear();
                    geometry.0.extend(
                        bounds
                            .iter()
                            .skip(1)
                            .step_by(2)
                            .take(len)
                            .map(|card| card.center().y),
                    );
                    geometry.1 = Some(window.content_mask().bounds);
                }
            })
            .id(SharedString::from(format!("reorder-column-{column}")))
            .flex()
            .flex_col()
            .children(
                cards
                    .into_iter()
                    .enumerate()
                    .flat_map(|(index, card)| [slot(index).into_any_element(), card]),
            )
            .child(slot(len))
            .when(active, |column| column.child(div().flex_shrink_0().h(tail)))
            .on_drag_move::<DraggedItem>({
                let geometry = geometry.clone();
                move |event, _, _| {
                    let pointer = event.event.position;
                    let geometry = geometry.borrow();
                    if event.bounds.contains(&pointer)
                        && geometry.1.is_some_and(|clip| clip.contains(&pointer))
                    {
                        preview.set(Some((column, insertion_slot(&geometry.0, pointer.y))));
                    } else if preview.get().is_some_and(|(hovered, _)| hovered == column) {
                        preview.set(None);
                    }
                }
            })
            .on_drop(move |drag: &DraggedItem, window, cx| {
                let index = shown_slot.unwrap_or_else(|| {
                    insertion_slot(&geometry.borrow().0, window.mouse_position().y)
                });
                on_drop(drag.clone(), index, window, cx);
            })
            .into_any_element()
    }
}

// A card's two halves lead to the slots on either side, including the gap itself.
fn insertion_slot(centers: &[Pixels], y: Pixels) -> usize {
    centers.partition_point(|&center| center <= y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_halves_share_the_same_slot_as_the_gap_between_them() {
        let centers = [px(40.), px(130.), px(270.)];
        for y in [41., 87., 129.] {
            assert_eq!(insertion_slot(&centers, px(y)), 1);
        }
        assert_eq!(insertion_slot(&centers, px(10.)), 0);
        assert_eq!(insertion_slot(&centers, px(190.)), 2);
        assert_eq!(insertion_slot(&centers, px(310.)), 3);
    }
}
