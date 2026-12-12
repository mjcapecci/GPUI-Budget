use gpui_kit::component::button::*;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{card, card_title, text_input};
use crate::model::{CategoryKind, UNASSIGNED, validate_category_name, validate_category_rename};
use crate::state::AppState;

/// Add, rename and delete categories, listed in separate Expense and Income sections
/// that each have their own add box.
///
/// Deleting asks for confirmation first. Transactions in the deleted category
/// (in every month) become unassigned; the database remembers which category
/// they came from.
pub struct CategoriesView {
    state: Entity<AppState>,
    expense_name: Entity<InputState>,
    income_name: Entity<InputState>,
    /// A validation error from the section it was added in.
    form_error: Option<(CategoryKind, SharedString)>,
    /// Confirmation shown after adding a category that restored transactions.
    notice: Option<(CategoryKind, SharedString)>,
    /// The category whose Delete button was clicked and awaits confirmation.
    confirming: Option<i64>,
    /// The category being renamed, and the box holding its new name.
    renaming: Option<i64>,
    rename_name: Entity<InputState>,
    rename_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

pub(super) fn transactions_label(count: usize) -> String {
    match count {
        1 => "1 transaction".into(),
        n => format!("{n} transactions"),
    }
}

impl CategoriesView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let expense_name = cx.new(|cx| {
            InputState::new(window, cx).placeholder("New expense category, like \"Groceries\"")
        });
        let income_name = cx.new(|cx| {
            InputState::new(window, cx).placeholder("New income category, like \"Salary\"")
        });
        let rename_name = cx.new(|cx| InputState::new(window, cx));
        let mut subscriptions = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &rename_name,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit_rename(cx);
                    }
                },
            ),
        ];
        for (input, kind) in [
            (&expense_name, CategoryKind::Expense),
            (&income_name, CategoryKind::Income),
        ] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit(kind, window, cx);
                    }
                },
            ));
        }
        Self {
            state,
            expense_name,
            income_name,
            form_error: None,
            notice: None,
            confirming: None,
            renaming: None,
            rename_name,
            rename_error: None,
            _subscriptions: subscriptions,
        }
    }

    fn name_input(&self, kind: CategoryKind) -> &Entity<InputState> {
        match kind {
            CategoryKind::Expense => &self.expense_name,
            CategoryKind::Income => &self.income_name,
        }
    }

    fn submit(&mut self, kind: CategoryKind, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.name_input(kind).clone();
        let text = input.read(cx).value();
        match validate_category_name(&text, &self.state.read(cx).categories) {
            Ok(name) => {
                let unassigned =
                    |s: &AppState| s.transaction_counts.get(&None).copied().unwrap_or(0);
                let before = unassigned(self.state.read(cx));
                self.state
                    .update(cx, |s, cx| s.add_category(name.clone(), kind, cx));
                let restored = before.saturating_sub(unassigned(self.state.read(cx)));
                self.notice = (restored > 0).then(|| {
                    let message = format!(
                        "Moved {} back into \"{name}\".",
                        transactions_label(restored)
                    );
                    (kind, message.into())
                });
                self.form_error = None;
                input.update(cx, |i, cx| i.set_value("", window, cx));
            }
            Err(message) => {
                self.form_error = Some((kind, message.into()));
                self.notice = None;
            }
        }
        cx.notify();
    }

    fn start_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.state.read(cx).category(id).map(|c| c.name.clone()) else {
            return;
        };
        self.renaming = Some(id);
        self.confirming = None;
        self.rename_error = None;
        self.rename_name.update(cx, |i, cx| {
            i.set_value(name, window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    fn submit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.renaming else {
            return;
        };
        let text = self.rename_name.read(cx).value();
        match validate_category_rename(&text, id, &self.state.read(cx).categories) {
            Ok(name) => {
                self.state
                    .update(cx, |s, cx| s.rename_category(id, name, cx));
                self.renaming = None;
                self.rename_error = None;
            }
            Err(message) => self.rename_error = Some(message.into()),
        }
        cx.notify();
    }

    /// The add box at the top of a section.
    fn render_add(&self, kind: CategoryKind, cx: &mut Context<Self>) -> impl IntoElement {
        let message = |m: &Option<(CategoryKind, SharedString)>| {
            m.as_ref()
                .filter(|(k, _)| *k == kind)
                .map(|(_, m)| m.clone())
        };
        let id = match kind {
            CategoryKind::Expense => "add-expense-category",
            CategoryKind::Income => "add-income-category",
        };
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(text_input(self.name_input(kind)).flex_1())
                    .child(Button::new(id).primary().label("Add").on_click(
                        cx.listener(move |this, _, window, cx| this.submit(kind, window, cx)),
                    )),
            )
            .when_some(message(&self.form_error), |this, error| {
                this.child(div().text_sm().text_color(cx.theme().danger).child(error))
            })
            .when_some(message(&self.notice), |this, notice| {
                this.child(div().text_sm().text_color(cx.theme().success).child(notice))
            })
    }

    /// A heading, add box and the categories of one kind.
    fn render_section(&self, kind: CategoryKind, cx: &mut Context<Self>) -> impl IntoElement {
        let add = self.render_add(kind, cx).into_any_element();
        let state = self.state.read(cx);
        let theme = cx.theme();
        let rows: Vec<AnyElement> = state
            .categories
            .iter()
            .filter(|c| c.kind == kind)
            .map(|category| {
                let id = category.id;
                let count = state
                    .transaction_counts
                    .get(&Some(id))
                    .copied()
                    .unwrap_or(0);
                let confirming = self.confirming == Some(id);
                let renaming = self.renaming == Some(id);
                let actions = if renaming {
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new(SharedString::from(format!("save-rename-{id}")))
                                .primary()
                                .compact()
                                .label("Save")
                                .on_click(cx.listener(|this, _, _, cx| this.submit_rename(cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("cancel-rename-{id}")))
                                .ghost()
                                .compact()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.renaming = None;
                                    cx.notify();
                                })),
                        )
                } else if confirming {
                    let prompt = if count == 0 {
                        format!("Delete \"{}\"?", category.name)
                    } else {
                        format!(
                            "Delete \"{}\" and move its {} to {UNASSIGNED}?",
                            category.name,
                            transactions_label(count)
                        )
                    };
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_sm().text_color(theme.danger).child(prompt))
                        .child(
                            Button::new(SharedString::from(format!("confirm-delete-{id}")))
                                .danger()
                                .compact()
                                .label("Delete")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.confirming = None;
                                    this.state.update(cx, |s, cx| s.delete_category(id, cx));
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("cancel-delete-{id}")))
                                .ghost()
                                .compact()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirming = None;
                                    cx.notify();
                                })),
                        )
                } else {
                    h_flex()
                        .child(
                            Button::new(SharedString::from(format!("rename-category-{id}")))
                                .ghost()
                                .compact()
                                .label("Rename")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_rename(id, window, cx)
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("delete-category-{id}")))
                                .ghost()
                                .compact()
                                .label("Delete")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.confirming = Some(id);
                                    this.renaming = None;
                                    cx.notify();
                                })),
                        )
                };
                let name = if renaming {
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(text_input(&self.rename_name))
                        .when_some(self.rename_error.clone(), |this, error| {
                            this.child(div().text_sm().text_color(theme.danger).child(error))
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(category.name.clone())
                        .into_any_element()
                };

                h_flex()
                    .gap_4()
                    .px_4()
                    .py_2()
                    .items_center()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .when(confirming, |this| this.bg(theme.list_active))
                    .child(name)
                    .child(
                        div()
                            .w(px(120.))
                            .text_right()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(transactions_label(count)),
                    )
                    .child(actions)
                    .into_any_element()
            })
            .collect();

        let (title, empty) = match kind {
            CategoryKind::Expense => ("Expense categories", "No expense categories yet."),
            CategoryKind::Income => ("Income categories", "No income categories yet."),
        };
        let none = rows.is_empty();
        card(cx)
            .flex_none()
            .overflow_hidden()
            .child(v_flex().gap_3().p_4().child(card_title(title)).child(add))
            .child(v_flex().children(rows).when(none, |this| {
                this.child(
                    div()
                        .px_4()
                        .py_3()
                        .border_t_1()
                        .border_color(theme.border.opacity(0.6))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(empty),
                )
            }))
    }
}

impl Render for CategoriesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let unassigned = self
            .state
            .read(cx)
            .transaction_counts
            .get(&None)
            .copied()
            .unwrap_or(0);
        v_flex()
            .id("categories")
            .size_full()
            .p_6()
            .gap_4()
            .overflow_y_scrollbar()
            .child(self.render_section(CategoryKind::Expense, cx))
            .child(self.render_section(CategoryKind::Income, cx))
            .when(unassigned > 0, |this| {
                this.child(
                    div().text_sm().text_color(cx.theme().muted_foreground).child(format!(
                        "{} {} from deleted categories. Re-add a deleted category with the same name and \
                         kind to move its transactions back, or edit them on the Transactions page.",
                        transactions_label(unassigned),
                        if unassigned == 1 { "is unassigned" } else { "are unassigned" },
                    )),
                )
            })
    }
}
