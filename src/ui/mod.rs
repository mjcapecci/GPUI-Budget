mod app_view;
mod budgets;
mod categories;
mod import;
mod payment_methods;
mod recurring;
mod settings;
mod summary;
mod transactions;

pub use app_view::AppView;
pub use budgets::BudgetsView;
pub use categories::CategoriesView;
pub use import::ImportView;
pub use payment_methods::PaymentMethodsView;
pub use recurring::RecurringView;
pub use settings::SettingsView;
pub use summary::SummaryView;
pub use transactions::{ShowCategory, TransactionsView};

/// The app's light and dark themes: a tinted page, white (or raised dark)
/// cards and one teal accent. See BUD-10 in BACKLOG.md.
const THEME: &str = include_str!("theme.json");

/// Use the app's own light and dark themes instead of gpui-kit's defaults.
/// Call before the window first picks a mode with `Theme::change`.
pub fn install_theme(cx: &mut App) {
    let themes = serde_json::from_str::<ThemeSet>(THEME)
        .expect("theme.json is a valid theme set")
        .themes;
    Theme::update(cx, |theme| {
        for config in themes {
            if config.mode.is_dark() {
                theme.dark_theme = Rc::new(config);
            } else {
                theme.light_theme = Rc::new(config);
            }
        }
    });
}

/// Register every page's keyboard shortcuts.
pub fn bind_keys(cx: &mut App) {
    import::bind_keys(cx);
    transactions::bind_keys(cx);
    app_view::bind_keys(cx);
}

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::*;

use crate::model::Money;

/// A raised surface holding one part of a page: a form, a list, a chart.
pub(super) fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(theme.group_box)
        .shadow_xs()
}

/// A card tinted with `color` that asks for attention, e.g. bills to enter.
pub(super) fn callout(color: Hsla, cx: &App) -> Div {
    v_flex()
        .flex_none()
        .gap_1()
        .px_4()
        .py_3()
        .rounded(cx.theme().radius_lg)
        .border_1()
        .border_color(color.opacity(0.45))
        .bg(color.opacity(0.07))
}

/// The heading at the top of a card.
pub(super) fn card_title(title: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}

/// A small rounded label tinted with `color`, e.g. "Over budget".
pub(super) fn pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_none()
        .px_2()
        .rounded_full()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .bg(color.opacity(0.14))
        .text_color(color)
        .child(text.into())
}

/// Digits of equal width, so amounts in a column line up.
pub(super) fn tabular_figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// "+$2,400.00" for income, "−$84.20" for an expense.
pub(super) fn signed_amount(amount: Money, income: bool) -> String {
    format!("{}{amount}", if income { "+" } else { "−" })
}

/// Green for income, the normal text color for expenses.
pub(super) fn amount_color(income: bool, cx: &App) -> Hsla {
    if income {
        cx.theme().success
    } else {
        cx.theme().foreground
    }
}

/// A text input that takes focus wherever its box is clicked.
///
/// `Input` only focuses when the click lands on the line of text itself, so
/// clicks on its padding are ignored. Size the returned wrapper, not the input.
pub(super) fn text_input(state: &Entity<InputState>) -> Div {
    let focus = state.clone();
    div()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focus.update(cx, |input, cx| input.focus(window, cx));
        })
        .child(Input::new(state))
}

/// Wrap `child` so hovering it shows a tooltip, used to advertise a shortcut.
pub(super) fn hint(id: &'static str, text: &'static str, child: Div) -> Stateful<Div> {
    div()
        .id(id)
        .child(child.w_full())
        .tooltip(move |window, cx| Tooltip::new(text).build(window, cx))
}

/// A small muted caption above a form field.
pub(super) fn field(label: &'static str, input: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(input)
}

/// One line of text that ends in "…" when it doesn't fit, and only then shows
/// the full text in a tooltip on hover.
pub(super) fn truncated_text(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
) -> Stateful<Div> {
    let text: SharedString = text.into();
    // Measured each frame once the cell's width is known.
    let truncated = Rc::new(Cell::new(false));
    div()
        .id(id)
        .min_w_0()
        .truncate()
        .child(text.clone())
        .on_prepaint({
            let truncated = truncated.clone();
            let text = text.clone();
            move |bounds, window, _| {
                let style = window.text_style();
                let font_size = style.font_size.to_pixels(window.rem_size());
                let run = style.to_run(text.len());
                let line = window
                    .text_system()
                    .shape_line(text, font_size, &[run], None);
                truncated.set(line.width() > bounds.size.width);
            }
        })
        .tooltip(move |window, cx| {
            if truncated.get() {
                Tooltip::new(text.clone()).build(window, cx)
            } else {
                cx.new(|_| EmptyView).into()
            }
        })
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::{ThemeSet, try_parse_color};

    /// gpui-kit falls back to its default for a color it can't parse, so a
    /// typo in theme.json would go unnoticed.
    #[test]
    fn theme_colors_parse() {
        let set: ThemeSet = serde_json::from_str(super::THEME).unwrap();
        assert_eq!(set.themes.len(), 2);
        for theme in &set.themes {
            let colors = serde_json::to_value(&theme.colors).unwrap();
            for (key, value) in colors.as_object().unwrap() {
                if let Some(value) = value.as_str() {
                    assert!(
                        try_parse_color(value).is_ok(),
                        "{}: {key} = {value}",
                        theme.name
                    );
                }
            }
        }
    }
}
