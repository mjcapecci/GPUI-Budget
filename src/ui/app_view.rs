use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{
    BudgetsView, ImportView, RecurringView, SettingsView, ShowCategory, SummaryView,
    TransactionsView,
};
use crate::state::AppState;

actions!(
    app,
    [
        PreviousMonth,
        NextMonth,
        NewTransaction,
        FocusSearch,
        GoToPage1,
        GoToPage2,
        GoToPage3,
        GoToPage4,
        GoToPage5,
    ]
);

/// Window-wide shortcuts: ⌘[ ⌘] for months, ⌘N new entry, ⌘F search and
/// ⌘1 to ⌘5 for the sidebar pages.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-[", PreviousMonth, None),
        KeyBinding::new("secondary-]", NextMonth, None),
        KeyBinding::new("secondary-n", NewTransaction, None),
        KeyBinding::new("secondary-f", FocusSearch, None),
        KeyBinding::new("secondary-1", GoToPage1, None),
        KeyBinding::new("secondary-2", GoToPage2, None),
        KeyBinding::new("secondary-3", GoToPage3, None),
        KeyBinding::new("secondary-4", GoToPage4, None),
        KeyBinding::new("secondary-5", GoToPage5, None),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Transactions,
    Recurring,
    Import,
    Budgets,
    Summary,
    Settings,
}

impl Page {
    /// The pages listed at the top of the sidebar. Settings sits at the bottom.
    const MAIN: [Page; 5] = [
        Page::Transactions,
        Page::Recurring,
        Page::Import,
        Page::Budgets,
        Page::Summary,
    ];

    /// The shortcut key for a main page: ⌘1 for the first, and so on.
    fn shortcut(self) -> Option<usize> {
        Self::MAIN.iter().position(|p| *p == self).map(|i| i + 1)
    }

    fn label(self) -> &'static str {
        match self {
            Page::Transactions => "Transactions",
            Page::Recurring => "Recurring",
            Page::Import => "Import",
            Page::Budgets => "Budgets",
            Page::Summary => "Summary",
            Page::Settings => "Settings",
        }
    }

    /// Whether the page shows one month's data, so needs the month switcher.
    fn is_monthly(self) -> bool {
        !matches!(self, Page::Recurring | Page::Import | Page::Settings)
    }
}

/// Top-level window view: sidebar navigation, month switcher and the active page.
pub struct AppView {
    state: Entity<AppState>,
    /// Focused when no page field is, so window-wide shortcuts always have a
    /// dispatch path.
    focus_handle: FocusHandle,
    page: Page,
    transactions: Entity<TransactionsView>,
    recurring: Entity<RecurringView>,
    import: Entity<ImportView>,
    budgets: Entity<BudgetsView>,
    summary: Entity<SummaryView>,
    settings: Entity<SettingsView>,
}

impl AppView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        match state.read(cx).saved_theme_mode() {
            Some(mode) => Theme::change(mode, Some(window), cx),
            None => Theme::sync_system_appearance(Some(window), cx),
        }
        let budgets = cx.new(|cx| BudgetsView::new(state.clone(), window, cx));
        let summary = cx.new(|cx| SummaryView::new(state.clone(), cx));
        cx.subscribe_in(
            &budgets,
            window,
            |this, _, ShowCategory(category), window, cx| this.show_category(*category, window, cx),
        )
        .detach();
        cx.subscribe_in(
            &summary,
            window,
            |this, _, ShowCategory(category), window, cx| this.show_category(*category, window, cx),
        )
        .detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            focus_handle,
            transactions: cx.new(|cx| TransactionsView::new(state.clone(), window, cx)),
            recurring: cx.new(|cx| RecurringView::new(state.clone(), window, cx)),
            import: cx.new(|cx| ImportView::new(state.clone(), window, cx)),
            budgets,
            summary,
            settings: cx.new(|cx| SettingsView::new(state.clone(), window, cx)),
            state,
            page: Page::Transactions,
        }
    }

    /// Open Transactions filtered to a category in the selected month.
    fn show_category(
        &mut self,
        category: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page = Page::Transactions;
        window.focus(&self.focus_handle, cx);
        self.transactions
            .update(cx, |v, cx| v.show_category(category, window, cx));
        cx.notify();
    }

    fn go_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        // The page being replaced may have held focus; fall back to the root.
        window.focus(&self.focus_handle, cx);
        if page == Page::Import {
            self.import.update(cx, |v, cx| v.focus(window, cx));
        }
        cx.notify();
    }

    fn go_to_shortcut(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = Page::MAIN.get(n - 1) {
            self.go_to(*page, window, cx);
        }
    }

    /// Step the month, on pages that show one.
    fn step_month(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.page.is_monthly() {
            self.state.update(cx, |s, cx| {
                s.set_month(
                    if forward {
                        s.month.next()
                    } else {
                        s.month.prev()
                    },
                    cx,
                )
            });
        }
    }

    /// Show Transactions, then run `f` on it once it has rendered so its
    /// fields can take focus.
    fn on_transactions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: fn(&mut TransactionsView, &mut Window, &mut Context<TransactionsView>),
    ) {
        self.go_to(Page::Transactions, window, cx);
        let view = self.transactions.clone();
        window.defer(cx, move |window, cx| {
            view.update(cx, |v, cx| f(v, window, cx));
        });
    }

    fn render_nav_button(&self, page: Page, cx: &mut Context<Self>) -> Button {
        // Bills whose amount needs entering are counted on Transactions, so
        // they're noticed from any page.
        let pending = match page {
            Page::Transactions => self.state.read(cx).pending.len(),
            _ => 0,
        };
        let theme = cx.theme();
        let selected = self.page == page;
        // The selected page sits on a raised chip with an accent bar.
        let style = if selected {
            ButtonCustomVariant::new(cx)
                .color(theme.sidebar_accent)
                .foreground(theme.sidebar_accent_foreground)
                .hover(theme.sidebar_accent)
                .active(theme.sidebar_accent)
                .shadow(true)
        } else {
            ButtonCustomVariant::new(cx)
                .foreground(theme.sidebar_foreground)
                .hover(theme.sidebar_accent.opacity(0.6))
                .active(theme.sidebar_accent)
        };
        // Button centers its label, so pass it as a full-width child instead.
        Button::new(page.label())
            .accessibility_label(page.label())
            .custom(style)
            .child(
                div()
                    .w(px(3.))
                    .h(px(14.))
                    .rounded_full()
                    .when(selected, |this| this.bg(theme.primary)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(selected, |this| this.font_weight(FontWeight::MEDIUM))
                    .child(page.label()),
            )
            .when(pending > 0, |this| {
                this.child(
                    div()
                        .px_1p5()
                        .rounded_full()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(theme.warning)
                        .text_color(theme.warning_foreground)
                        .child(pending.to_string()),
                )
            })
            .w_full()
            .when_some(page.shortcut(), |this, n| {
                this.tooltip(format!("{} (⌘{n})", page.label()))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.go_to(page, window, cx)))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .w(px(184.))
            .h_full()
            .p_3()
            .gap_0p5()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(
                h_flex()
                    .px_2()
                    .pt_1()
                    .pb_4()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme.radius)
                            .bg(theme.primary)
                            .text_color(theme.primary_foreground)
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child("$"),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Budget"),
                    ),
            )
            .children(Page::MAIN.map(|page| self.render_nav_button(page, cx)))
            .child(div().flex_1())
            .child(self.render_nav_button(Page::Settings, cx))
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .h(px(57.))
            .flex_none()
            .px_6()
            .gap_3()
            .items_center()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.page.label()),
            )
            .child(div().flex_1())
            .when(self.page.is_monthly(), |this| {
                this.child(self.render_month_switcher(cx))
            })
    }

    fn render_month_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let month = self.state.read(cx).month;
        let viewing_other = month != crate::model::Month::current();
        h_flex()
            .gap_1()
            .p_0p5()
            .items_center()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                Button::new("prev-month")
                    .ghost()
                    .compact()
                    .label("‹")
                    .tooltip("Previous month (⌘[)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state
                            .update(cx, |s, cx| s.set_month(s.month.prev(), cx));
                    })),
            )
            .child(
                div()
                    .min_w(px(130.))
                    .text_center()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(month.label()),
            )
            .child(
                Button::new("next-month")
                    .ghost()
                    .compact()
                    .label("›")
                    .tooltip("Next month (⌘])")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state
                            .update(cx, |s, cx| s.set_month(s.month.next(), cx));
                    })),
            )
            .when(viewing_other, |this| {
                this.child(
                    Button::new("today-month")
                        .ghost()
                        .compact()
                        .label("Today")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.update(cx, |s, cx| {
                                s.set_month(crate::model::Month::current(), cx)
                            });
                        })),
                )
            })
    }
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.state.read(cx).error.clone();
        let page: AnyView = match self.page {
            Page::Transactions => self.transactions.clone().into(),
            Page::Recurring => self.recurring.clone().into(),
            Page::Import => self.import.clone().into(),
            Page::Budgets => self.budgets.clone().into(),
            Page::Summary => self.summary.clone().into(),
            Page::Settings => self.settings.clone().into(),
        };

        h_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &PreviousMonth, _, cx| this.step_month(false, cx)))
            .on_action(cx.listener(|this, _: &NextMonth, _, cx| this.step_month(true, cx)))
            .on_action(cx.listener(|this, _: &NewTransaction, window, cx| {
                this.on_transactions(window, cx, TransactionsView::new_entry)
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.on_transactions(window, cx, TransactionsView::focus_search)
            }))
            .on_action(cx.listener(|this, _: &GoToPage1, w, cx| this.go_to_shortcut(1, w, cx)))
            .on_action(cx.listener(|this, _: &GoToPage2, w, cx| this.go_to_shortcut(2, w, cx)))
            .on_action(cx.listener(|this, _: &GoToPage3, w, cx| this.go_to_shortcut(3, w, cx)))
            .on_action(cx.listener(|this, _: &GoToPage4, w, cx| this.go_to_shortcut(4, w, cx)))
            .on_action(cx.listener(|this, _: &GoToPage5, w, cx| this.go_to_shortcut(5, w, cx)))
            .child(self.render_sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(self.render_header(cx))
                    .when_some(error, |this, error| {
                        this.child(
                            div()
                                .mx_6()
                                .mb_2()
                                .px_3()
                                .py_2()
                                .rounded(cx.theme().radius)
                                .border_1()
                                .border_color(cx.theme().danger.opacity(0.4))
                                .bg(cx.theme().danger.opacity(0.1))
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(format!("Database error: {error}")),
                        )
                    })
                    .child(div().flex_1().min_h_0().child(page)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Page;

    #[test]
    fn main_pages_have_numbered_shortcuts() {
        assert_eq!(Page::Transactions.shortcut(), Some(1));
        assert_eq!(Page::Budgets.shortcut(), Some(4));
        assert_eq!(Page::Summary.shortcut(), Some(5));
        assert_eq!(Page::Settings.shortcut(), None);
    }
}
