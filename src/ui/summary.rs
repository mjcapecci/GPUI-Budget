use gpui_kit::component::chart::*;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use std::cell::Cell;
use std::rc::Rc;

use super::{ShowCategory, card, card_title, signed_amount, tabular_figures};
use crate::model::{Money, UNASSIGNED};
use crate::state::AppState;

#[derive(Clone)]
struct Bar {
    /// `None` for the unassigned transactions.
    category: Option<i64>,
    name: SharedString,
    dollars: f64,
    over: bool,
}

/// Income, expenses and net for the month plus spending by category and by
/// payment method. Clicking a category's bar shows its transactions.
pub struct SummaryView {
    state: Entity<AppState>,
}

impl SummaryView {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

impl EventEmitter<ShowCategory> for SummaryView {}

fn stat_card(label: &'static str, value: String, color: Hsla, cx: &App) -> impl IntoElement {
    card(cx)
        .flex_1()
        .gap_1()
        .p_4()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::SEMIBOLD)
                .font_features(tabular_figures())
                .text_color(color)
                .child(value),
        )
}

/// One line of the payment method table. `muted` marks the catch-all rows.
fn payment_row(name: SharedString, spent: Money, muted: bool, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .px_4()
        .py_2()
        .border_t_1()
        .border_color(theme.border.opacity(0.6))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(muted, |this| {
                    this.italic().text_color(theme.muted_foreground)
                })
                .child(name),
        )
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .font_features(tabular_figures())
                .when(spent.0 == 0, |this| this.text_color(theme.muted_foreground))
                .child(spent.to_string()),
        )
}

impl Render for SummaryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let theme = cx.theme();
        let summary = state.summary.clone();
        let net = summary.net();

        let spending = &state.payment_method_spending;
        let mut payment_rows: Vec<AnyElement> = spending
            .by_method
            .iter()
            .map(|(p, spent)| {
                payment_row(p.name.clone().into(), *spent, false, cx).into_any_element()
            })
            .collect();
        if spending.unassigned.0 > 0 {
            payment_rows.push(
                payment_row(UNASSIGNED.into(), spending.unassigned, true, cx).into_any_element(),
            );
        }
        if spending.unspecified.0 > 0 && !payment_rows.is_empty() {
            payment_rows.push(
                payment_row("No payment method".into(), spending.unspecified, true, cx)
                    .into_any_element(),
            );
        }

        let mut bars: Vec<Bar> = state
            .statuses
            .iter()
            .filter(|s| s.spent.0 > 0)
            .map(|s| Bar {
                category: Some(s.category.id),
                name: s.category.name.clone().into(),
                dollars: s.spent.0 as f64 / 100.0,
                over: s.is_over_budget(),
            })
            .collect();
        if summary.unassigned_expenses.0 > 0 {
            bars.push(Bar {
                category: None,
                name: UNASSIGNED.into(),
                dollars: summary.unassigned_expenses.0 as f64 / 100.0,
                over: false,
            });
        }
        bars.sort_by(|a, b| b.dollars.total_cmp(&a.dollars));

        let (normal, danger) = (theme.chart_2, theme.danger);
        let chart: AnyElement = if bars.is_empty() {
            div()
                .p_6()
                .text_center()
                .text_color(theme.muted_foreground)
                .child("No spending recorded this month.")
                .into_any_element()
        } else {
            // The chart has no click handler, so remember the bar its tooltip
            // was last drawn for. The tooltip only shows over a bar, so this
            // stays `None` over the axis labels.
            let hovered: Rc<Cell<Option<Option<i64>>>> = Rc::new(Cell::new(None));
            div()
                .id("spending-chart")
                .h(px(320.))
                .cursor_pointer()
                .on_click(cx.listener({
                    let hovered = hovered.clone();
                    move |_, _, _, cx| {
                        if let Some(category) = hovered.get() {
                            cx.emit(ShowCategory(category));
                        }
                    }
                }))
                .child(
                    BarChart::new(bars)
                        .band(|b: &Bar| b.name.clone())
                        .tooltip_title(move |b: &Bar| {
                            hovered.set(Some(b.category));
                            b.name.clone()
                        })
                        .value(|b: &Bar| b.dollars)
                        .fill(move |b: &Bar, _, _, _| if b.over { danger } else { normal })
                        .label(|b: &Bar| Money((b.dollars * 100.0).round() as i64).to_string())
                        .tooltip_value(|_, v| Money((v * 100.0).round() as i64).to_string().into())
                        .corner_radii(px(4.)),
                )
                .into_any_element()
        };

        v_flex()
            .id("summary")
            .size_full()
            .px_6()
            .pt_1()
            .pb_6()
            .gap_4()
            .overflow_y_scrollbar()
            .child(
                h_flex()
                    .gap_4()
                    .child(stat_card(
                        "INCOME",
                        summary.income.to_string(),
                        theme.success,
                        cx,
                    ))
                    .child(stat_card(
                        "EXPENSES",
                        summary.expenses.to_string(),
                        theme.foreground,
                        cx,
                    ))
                    .child(stat_card(
                        "NET",
                        signed_amount(Money(net.0.abs()), net.0 >= 0),
                        if net.0 < 0 {
                            theme.danger
                        } else {
                            theme.success
                        },
                        cx,
                    )),
            )
            .child(
                card(cx)
                    .flex_none()
                    .gap_3()
                    .p_4()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(card_title("Spending by category"))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(legend("Within budget", normal))
                                    .child(legend("Over budget", danger))
                                    .child("Click a bar to see its transactions"),
                            ),
                    )
                    .child(chart),
            )
            .when(!payment_rows.is_empty(), |this| {
                this.child(
                    card(cx)
                        .flex_none()
                        .child(
                            div()
                                .px_4()
                                .pt_4()
                                .pb_3()
                                .child(card_title("Spending by payment method")),
                        )
                        .children(payment_rows),
                )
            })
    }
}

/// A colored square and its label in the chart's legend.
fn legend(label: &'static str, color: Hsla) -> impl IntoElement {
    h_flex()
        .gap_1p5()
        .items_center()
        .child(div().size_2().rounded_sm().bg(color))
        .child(label)
}
