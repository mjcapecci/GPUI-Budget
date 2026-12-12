use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::progress::*;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{ShowCategory, card, pill, tabular_figures, text_input};
use crate::model::{Money, Month};
use crate::state::AppState;

/// Per-category monthly budgets with spent-vs-limit progress bars.
///
/// Each limit input saves on Enter or when it loses focus. Clearing an input
/// removes this month's budget, so the category falls back to the most recent
/// earlier month's budget (if any). Clicking a category shows its transactions.
pub struct BudgetsView {
    state: Entity<AppState>,
    inputs: HashMap<i64, Entity<InputState>>,
    input_subscriptions: HashMap<i64, Subscription>,
    month: Month,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl BudgetsView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![cx.observe_in(&state, window, |this, state, window, cx| {
            this.sync_categories(window, cx);
            let month = state.read(cx).month;
            if month != this.month {
                this.month = month;
                this.error = None;
                this.sync_inputs(window, cx);
            }
            cx.notify();
        })];

        let mut view = Self {
            month: state.read(cx).month,
            state,
            inputs: HashMap::new(),
            input_subscriptions: HashMap::new(),
            error: None,
            _subscriptions: subscriptions,
        };
        view.sync_categories(window, cx);
        view.sync_inputs(window, cx);
        view
    }

    /// Add an input for each new category and drop those of deleted ones.
    fn sync_categories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let category_ids: Vec<i64> = self
            .state
            .read(cx)
            .statuses
            .iter()
            .map(|s| s.category.id)
            .collect();
        self.inputs.retain(|id, _| category_ids.contains(id));
        self.input_subscriptions
            .retain(|id, _| category_ids.contains(id));

        for category_id in category_ids {
            if self.inputs.contains_key(&category_id) {
                continue;
            }
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("No budget"));
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.save(category_id, window, cx);
                    }
                },
            );
            self.inputs.insert(category_id, input);
            self.input_subscriptions.insert(category_id, subscription);
        }
    }

    /// Fill every input with the selected month's budget.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let budgets: Vec<(i64, Option<Money>)> = self
            .state
            .read(cx)
            .statuses
            .iter()
            .map(|s| (s.category.id, s.budget))
            .collect();
        for (id, budget) in budgets {
            if let Some(input) = self.inputs.get(&id) {
                let text = budget.map(Money::to_plain).unwrap_or_default();
                input.update(cx, |i, cx| i.set_value(text, window, cx));
            }
        }
    }

    fn save(&mut self, category_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.inputs.get(&category_id).cloned() else {
            return;
        };
        let text = input.read(cx).value();
        let limit = if text.trim().is_empty() {
            None
        } else {
            match Money::parse(&text).filter(|m| m.0 >= 0) {
                Some(m) => Some(m),
                None => {
                    self.error = Some(format!("\"{text}\" isn't a valid amount.").into());
                    cx.notify();
                    return;
                }
            }
        };

        let current = self
            .state
            .read(cx)
            .statuses
            .iter()
            .find(|s| s.category.id == category_id)
            .and_then(|s| s.budget);
        self.error = None;
        if limit != current {
            self.state
                .update(cx, |s, cx| s.set_budget(category_id, limit, cx));
        }
        // Normalize the text (e.g. "50" -> "50.00", or show an inherited budget).
        let budget = self
            .state
            .read(cx)
            .statuses
            .iter()
            .find(|s| s.category.id == category_id)
            .and_then(|s| s.budget);
        let text = budget.map(Money::to_plain).unwrap_or_default();
        input.update(cx, |i, cx| i.set_value(text, window, cx));
        cx.notify();
    }
}

impl EventEmitter<ShowCategory> for BudgetsView {}

impl Render for BudgetsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let theme = cx.theme();

        let total_budget: i64 = state
            .statuses
            .iter()
            .filter_map(|s| s.budget)
            .map(|m| m.0)
            .sum();
        let total_spent: i64 = state.statuses.iter().map(|s| s.spent.0).sum();
        let over_count = state.statuses.iter().filter(|s| s.is_over_budget()).count();

        let rows =
            state.statuses.iter().enumerate().map(|(ix, status)| {
                let category_id = status.category.id;
                let click_id = SharedString::from(format!("budget-{category_id}"));
                let show_transactions =
                    cx.listener(move |_, _, _, cx| cx.emit(ShowCategory(Some(category_id))));
                let over = status.is_over_budget();
                let bar_color = if over {
                    theme.danger
                } else if status.used_fraction() >= 0.85 {
                    theme.warning
                } else {
                    theme.primary
                };
                let detail = match status.remaining() {
                    Some(r) if r.0 < 0 => format!("{} spent", status.spent),
                    Some(r) => format!("{} spent · {} left", status.spent, r),
                    None => format!("{} spent", status.spent),
                };

                h_flex()
                    .gap_4()
                    .px_3()
                    .py_2()
                    .items_center()
                    .when(ix > 0, |this| {
                        this.border_t_1().border_color(theme.border.opacity(0.6))
                    })
                    .child(
                        v_flex()
                            .id(click_id)
                            .flex_1()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(theme.radius)
                            .cursor_pointer()
                            .hover(|this| this.bg(theme.list_hover))
                            .on_click(show_transactions)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(status.category.name.clone()),
                                    )
                                    .children(status.remaining().filter(|r| r.0 < 0).map(|r| {
                                        pill(format!("{} over", Money(-r.0)), theme.danger)
                                    }))
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_features(tabular_figures())
                                            .text_color(theme.muted_foreground)
                                            .child(detail),
                                    ),
                            )
                            .child(
                                Progress::new(SharedString::from(format!(
                                    "progress-{}",
                                    status.category.id
                                )))
                                .value(status.used_fraction() * 100.0)
                                .color(bar_color),
                            ),
                    )
                    .children(self.inputs.get(&status.category.id).map(|input| {
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(div().text_color(theme.muted_foreground).child("$"))
                            .child(text_input(input).w(px(110.)))
                    }))
            });

        let used = if total_budget > 0 {
            total_spent as f32 / total_budget as f32
        } else {
            0.
        };
        let overview = card(cx)
            .flex_none()
            .gap_3()
            .p_4()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .font_features(tabular_figures())
                            .child(Money(total_spent).to_string()),
                    )
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(format!("of {} budgeted", Money(total_budget))),
                    )
                    .child(div().flex_1())
                    .when(over_count > 0, |this| {
                        this.child(pill(
                            match over_count {
                                1 => "1 category over budget".to_string(),
                                n => format!("{n} categories over budget"),
                            },
                            theme.danger,
                        ))
                    }),
            )
            .child(
                Progress::new("progress-total")
                    .value((used * 100.).min(100.))
                    .color(if total_spent > total_budget && total_budget > 0 {
                        theme.danger
                    } else {
                        theme.primary
                    }),
            )
            .child(div().text_sm().text_color(theme.muted_foreground).child(
                "Set a monthly limit for each category. Limits carry forward to later \
                 months. Click a category to see its transactions.",
            ));

        v_flex()
            .id("budgets")
            .size_full()
            .px_6()
            .pt_1()
            .pb_6()
            .gap_4()
            .overflow_y_scrollbar()
            .child(overview)
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_sm().text_color(theme.danger).child(error))
            })
            .child(card(cx).flex_none().py_1().children(rows))
    }
}
