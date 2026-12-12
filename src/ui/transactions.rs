use chrono::{Datelike as _, Days, Local, NaiveDate};
use gpui_kit::component::button::*;
use gpui_kit::component::calendar::Date;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::date_picker::{DatePicker, DatePickerState, DateRangePreset};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::*;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use std::cmp::Ordering;
use std::time::Duration;

use super::{
    amount_color, callout, card, card_title, field, hint, signed_amount, tabular_figures,
    text_input, truncated_text,
};
use crate::model::{
    Category, CategoryKind, DueTransaction, Frequency, ListTotals, Money, Month, PaymentMethod,
    Transaction, TransactionInput, UNASSIGNED,
};
use crate::state::{AppState, Repeat};

actions!(transactions, [UndoDelete, CancelEdit]);

const CONTEXT: &str = "TransactionsView";

/// How long the Undo bar stays up after deleting a transaction.
const UNDO_TIMEOUT: Duration = Duration::from_secs(8);

/// ⌘Z on the Transactions page restores the last deleted transaction. Text
/// inputs on the page keep their own undo. Esc cancels an edit.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-z", UndoDelete, Some(CONTEXT)),
        KeyBinding::new("escape", CancelEdit, Some(CONTEXT)),
    ]);
}

/// The last deleted transaction, kept until the Undo bar goes away.
struct Deleted {
    transaction: Transaction,
    /// Dismisses the Undo bar after [`UNDO_TIMEOUT`].
    _timer: Task<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Date,
    Category,
    PaymentMethod,
    Note,
    Amount,
}

/// How the transaction list is ordered. Click a column header to sort by it,
/// click it again to reverse.
#[derive(Clone, Copy)]
struct Sort {
    column: SortColumn,
    descending: bool,
}

impl Default for Sort {
    /// Newest first, matching the order transactions are loaded in.
    fn default() -> Self {
        Self {
            column: SortColumn::Date,
            descending: true,
        }
    }
}

impl Sort {
    /// Sort by `column`, or reverse the direction if already sorted by it.
    /// Dates and amounts start out largest first, text columns A to Z.
    fn toggle(self, column: SortColumn) -> Self {
        if self.column == column {
            Self {
                column,
                descending: !self.descending,
            }
        } else {
            Self {
                column,
                descending: matches!(column, SortColumn::Date | SortColumn::Amount),
            }
        }
    }

    /// Order two transactions. Blank text values (no payment method, no note,
    /// unassigned category) always go last, whatever the direction.
    fn compare(self, state: &AppState, a: &Transaction, b: &Transaction) -> Ordering {
        let text = |a: Option<String>, b: Option<String>| match (a, b) {
            (Some(a), Some(b)) => self.directed(a.to_lowercase().cmp(&b.to_lowercase())),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        let category = |t: &Transaction| {
            t.category_id
                .and_then(|id| state.category(id))
                .map(|c| c.name.clone())
        };
        let payment_method = |t: &Transaction| {
            t.payment_method_id
                .and_then(|id| state.payment_method(id))
                .map(|p| p.name.clone())
        };
        let note = |t: &Transaction| Some(t.note.clone()).filter(|n| !n.trim().is_empty());
        // Income counts as positive and expenses as negative, as displayed.
        let signed = |t: &Transaction| {
            if state.kind_of(t) == Some(CategoryKind::Income) {
                t.amount.0
            } else {
                -t.amount.0
            }
        };

        match self.column {
            SortColumn::Date => self.directed(a.date.cmp(&b.date)),
            SortColumn::Category => text(category(a), category(b)),
            SortColumn::PaymentMethod => text(payment_method(a), payment_method(b)),
            SortColumn::Note => text(note(a), note(b)),
            SortColumn::Amount => self.directed(signed(a).cmp(&signed(b))),
        }
    }

    fn directed(self, ordering: Ordering) -> Ordering {
        if self.descending {
            ordering.reverse()
        } else {
            ordering
        }
    }
}

/// Width of the Delete button column, so the header lines up with rows.
const ACTIONS_WIDTH: Pixels = px(70.);

/// The category filter's "Unassigned" option. Category ids start at 1.
const UNASSIGNED_FILTER: i64 = 0;

/// Asks the app to open Transactions filtered to a category in the selected
/// month. `None` shows the unassigned transactions.
pub struct ShowCategory(pub Option<i64>);

/// Which transactions the search box and category filter let through.
struct Filter {
    /// Lowercased search text. Empty matches everything.
    query: String,
    /// A category id, [`UNASSIGNED_FILTER`], or `None` for every category.
    category: Option<i64>,
}

impl Filter {
    fn is_active(&self) -> bool {
        !self.query.is_empty() || self.category.is_some()
    }

    /// The search matches the note, category or payment method as shown in
    /// the list, ignoring case.
    fn matches(&self, state: &AppState, t: &Transaction) -> bool {
        let in_category = match self.category {
            None => true,
            Some(UNASSIGNED_FILTER) => t.category_id.is_none(),
            Some(id) => t.category_id == Some(id),
        };
        if !in_category {
            return false;
        }
        if self.query.is_empty() {
            return true;
        }
        let category = t
            .category_id
            .and_then(|id| state.category(id))
            .map_or(UNASSIGNED, |c| c.name.as_str());
        let payment_method = match t.payment_method_id.and_then(|id| state.payment_method(id)) {
            Some(p) => p.name.as_str(),
            None if t.previous_payment_method.is_some() => UNASSIGNED,
            None => "",
        };
        [t.note.as_str(), category, payment_method]
            .iter()
            .any(|text| text.to_lowercase().contains(&self.query))
    }
}

/// A category or payment method option in one of the form's dropdowns.
#[derive(Clone)]
pub(super) struct OptionItem {
    id: i64,
    title: SharedString,
}

impl OptionItem {
    pub(super) fn new(id: i64, title: impl Into<SharedString>) -> Self {
        Self {
            id,
            title: title.into(),
        }
    }
}

impl SelectItem for OptionItem {
    type Value = i64;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &i64 {
        &self.id
    }
}

fn category_item(c: &Category) -> OptionItem {
    OptionItem {
        id: c.id,
        title: match c.kind {
            CategoryKind::Income => format!("{} (income)", c.name),
            CategoryKind::Expense => c.name.clone(),
        }
        .into(),
    }
}

pub(super) fn category_items(categories: &[Category]) -> SearchableVec<OptionItem> {
    SearchableVec::new(categories.iter().map(category_item).collect::<Vec<_>>())
}

/// The category filter's options: every category, then Unassigned.
fn category_filter_items(categories: &[Category]) -> SearchableVec<OptionItem> {
    let unassigned = OptionItem {
        id: UNASSIGNED_FILTER,
        title: UNASSIGNED.into(),
    };
    SearchableVec::new(
        categories
            .iter()
            .map(category_item)
            .chain([unassigned])
            .collect::<Vec<_>>(),
    )
}

/// The repeat frequency dropdown's options, valued by months between payments.
pub(super) fn frequency_items() -> SearchableVec<OptionItem> {
    let items: Vec<OptionItem> = Frequency::ALL
        .into_iter()
        .map(|f| OptionItem {
            id: f.months() as i64,
            title: f.label().into(),
        })
        .collect();
    SearchableVec::new(items)
}

/// A frequency dropdown with Monthly selected.
pub(super) fn frequency_select(
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<SearchableVec<OptionItem>>> {
    cx.new(|cx| {
        let mut select = SelectState::new(frequency_items(), None, window, cx);
        select.set_selected_value(&(Frequency::Monthly.months() as i64), window, cx);
        select
    })
}

/// The frequency chosen in a dropdown from [`frequency_select`].
pub(super) fn selected_frequency(
    select: &Entity<SelectState<SearchableVec<OptionItem>>>,
    cx: &App,
) -> Frequency {
    select
        .read(cx)
        .selected_value()
        .and_then(|months| Frequency::from_months(*months as i32))
        .unwrap_or(Frequency::Monthly)
}

/// A date picker for a recurring transaction's optional last payment.
pub(super) fn end_date_picker(window: &mut Window, cx: &mut App) -> Entity<DatePickerState> {
    cx.new(|cx| DatePickerState::new(window, cx).date_format("%b %-d, %Y"))
}

/// "1 recurring transaction", "3 recurring transactions".
fn recurring_label(count: usize) -> String {
    match count {
        1 => "1 recurring transaction".into(),
        n => format!("{n} recurring transactions"),
    }
}

pub(super) fn payment_method_items(payment_methods: &[PaymentMethod]) -> SearchableVec<OptionItem> {
    let items: Vec<OptionItem> = payment_methods
        .iter()
        .map(|p| OptionItem {
            id: p.id,
            title: p.name.clone().into(),
        })
        .collect();
    SearchableVec::new(items)
}

/// Replace a dropdown's options, keeping the selection if it still exists.
pub(super) fn set_options(
    select: &Entity<SelectState<SearchableVec<OptionItem>>>,
    items: SearchableVec<OptionItem>,
    window: &mut Window,
    cx: &mut App,
) {
    select.update(cx, |select, cx| {
        let selected = select.selected_value().copied();
        select.set_items(items, window, cx);
        match selected {
            Some(id) => select.set_selected_value(&id, window, cx),
            None => select.set_selected_index(None, window, cx),
        }
    });
}

/// Quick picks shown beside the date picker's calendar.
fn date_presets() -> Vec<DateRangePreset> {
    let today = Local::now().date_naive();
    let mut presets = vec![DateRangePreset::single("Today", today)];
    if let Some(yesterday) = today.checked_sub_days(Days::new(1)) {
        presets.push(DateRangePreset::single("Yesterday", yesterday));
    }
    presets
}

/// The month's transactions, or every month's, with an add/edit form and
/// search and category filters above the list.
pub struct TransactionsView {
    state: Entity<AppState>,
    date: Entity<DatePickerState>,
    amount: Entity<InputState>,
    note: Entity<InputState>,
    category: Entity<SelectState<SearchableVec<OptionItem>>>,
    /// Optional, and only used for expenses.
    payment_method: Entity<SelectState<SearchableVec<OptionItem>>>,
    /// Whether "Repeat" is checked, making the transaction recurring.
    repeat: bool,
    frequency: Entity<SelectState<SearchableVec<OptionItem>>>,
    /// The optional last payment of a new recurring transaction.
    repeat_end: Entity<DatePickerState>,
    /// The transaction being edited, or `None` when adding a new one.
    editing: Option<i64>,
    /// The series the edited transaction is a payment of, if any.
    editing_series: Option<i64>,
    /// Whether an edited payment's changes also apply to the series' later
    /// payments.
    apply_to_series: bool,
    /// Whether "Amount varies" is checked under "Repeat".
    repeat_varies: bool,
    /// The estimate of the edited payment, when its amount still needs
    /// entering.
    editing_estimate: Option<Money>,
    /// Whether the due recurring payments are listed one by one.
    due_expanded: bool,
    form_error: Option<SharedString>,
    month: Month,
    /// The categories the dropdown was last built from.
    categories: Vec<Category>,
    /// The payment methods the dropdown was last built from.
    payment_methods: Vec<PaymentMethod>,
    sort: Sort,
    search: Entity<InputState>,
    category_filter: Entity<SelectState<SearchableVec<OptionItem>>>,
    /// Set while the Undo bar is shown.
    deleted: Option<Deleted>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TransactionsView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let month = state.read(cx).month;
        let categories = state.read(cx).categories.clone();
        let payment_methods = state.read(cx).payment_methods.clone();

        let date = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx).date_format("%a, %b %-d, %Y");
            picker.set_date(month.default_entry_date(), window, cx);
            picker
        });
        let amount = cx.new(|cx| InputState::new(window, cx).placeholder("0.00"));
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Note (optional)"));
        let category = cx.new(|cx| {
            SelectState::new(category_items(&categories), None, window, cx).searchable(true)
        });
        let payment_method = cx.new(|cx| {
            SelectState::new(payment_method_items(&payment_methods), None, window, cx)
                .searchable(true)
        });

        let frequency = frequency_select(window, cx);
        let repeat_end = end_date_picker(window, cx);

        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search notes, categories and payment methods")
        });
        let category_filter = cx.new(|cx| {
            SelectState::new(category_filter_items(&categories), None, window, cx).searchable(true)
        });

        let mut subscriptions = Vec::new();
        for input in [&amount, &note] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit(window, cx);
                    }
                },
            ));
        }
        subscriptions.push(cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        }));
        // Payment method is disabled while an income category is chosen, and
        // the list re-filters when the category filter changes.
        for select in [&category, &category_filter] {
            subscriptions.push(cx.subscribe(
                select,
                |_, _, _: &SelectEvent<SearchableVec<OptionItem>>, cx| cx.notify(),
            ));
        }
        // When the month changes, move the default date of a fresh form into it.
        subscriptions.push(cx.observe_in(&state, window, |this, state, window, cx| {
            // A pending undo is dropped when categories or payment methods
            // change, so it can't restore a transaction pointing at one that
            // was deleted.
            if state.read(cx).categories != this.categories {
                this.categories = state.read(cx).categories.clone();
                set_options(&this.category, category_items(&this.categories), window, cx);
                let items = category_filter_items(&this.categories);
                set_options(&this.category_filter, items, window, cx);
                this.deleted = None;
            }
            if state.read(cx).payment_methods != this.payment_methods {
                this.payment_methods = state.read(cx).payment_methods.clone();
                let items = payment_method_items(&this.payment_methods);
                set_options(&this.payment_method, items, window, cx);
                this.deleted = None;
            }
            let month = state.read(cx).month;
            if month != this.month {
                this.month = month;
                if this.editing.is_none() {
                    this.date.update(cx, |picker, cx| {
                        picker.set_date(month.default_entry_date(), window, cx)
                    });
                }
            }
            cx.notify();
        }));

        Self {
            state,
            date,
            amount,
            note,
            category,
            payment_method,
            repeat: false,
            frequency,
            repeat_end,
            editing: None,
            editing_series: None,
            apply_to_series: false,
            repeat_varies: false,
            editing_estimate: None,
            due_expanded: false,
            form_error: None,
            month,
            categories,
            payment_methods,
            sort: Sort::default(),
            search,
            category_filter,
            deleted: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn filter(&self, cx: &App) -> Filter {
        Filter {
            query: self.search.read(cx).value().trim().to_lowercase(),
            category: self.category_filter.read(cx).selected_value().copied(),
        }
    }

    /// Show only `category`'s transactions in the selected month. `None` shows
    /// the unassigned ones.
    pub fn show_category(
        &mut self,
        category: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |s, cx| s.set_all_time(false, cx));
        self.search.update(cx, |i, cx| i.set_value("", window, cx));
        let id = category.unwrap_or(UNASSIGNED_FILTER);
        self.category_filter
            .update(cx, |s, cx| s.set_selected_value(&id, window, cx));
        cx.notify();
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.set_value("", window, cx));
        self.category_filter
            .update(cx, |s, cx| s.set_selected_index(None, window, cx));
        cx.notify();
    }

    fn income_selected(&self, cx: &App) -> bool {
        let state = self.state.read(cx);
        self.category
            .read(cx)
            .selected_value()
            .and_then(|id| state.category(*id))
            .is_some_and(|c| c.kind == CategoryKind::Income)
    }

    fn read_form(&self, cx: &App) -> Result<TransactionInput, &'static str> {
        let date = self.date.read(cx).date().start().ok_or("Choose a date.")?;
        let category_id = *self
            .category
            .read(cx)
            .selected_value()
            .ok_or("Choose a category.")?;
        let amount = Money::parse(&self.amount.read(cx).value())
            .filter(|m| m.0 > 0)
            .ok_or("Enter a positive amount, like 12.50.")?;
        let payment_method_id = if self.income_selected(cx) {
            None
        } else {
            self.payment_method.read(cx).selected_value().copied()
        };
        Ok(TransactionInput {
            date,
            amount,
            category_id,
            payment_method_id,
            note: self.note.read(cx).value().trim().to_string(),
        })
    }

    /// How a new or not-yet-recurring transaction should repeat, if
    /// "Repeat" is checked.
    fn read_repeat(&self, date: NaiveDate, cx: &App) -> Result<Option<Repeat>, &'static str> {
        if !self.repeat || self.editing_series.is_some() {
            return Ok(None);
        }
        let end = self
            .repeat_end
            .read(cx)
            .date()
            .start()
            .map(Month::containing);
        if end.is_some_and(|end| end < Month::containing(date)) {
            return Err("The last payment can't be before this one.");
        }
        Ok(Some(Repeat {
            frequency: selected_frequency(&self.frequency, cx),
            end,
            varies: self.repeat_varies,
        }))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = self
            .read_form(cx)
            .and_then(|input| Ok((self.read_repeat(input.date, cx)?, input)));
        match form {
            Ok((repeat, input)) => {
                let editing = self.editing;
                let apply_to_series = self.editing_series.is_some() && self.apply_to_series;
                self.state.update(cx, |s, cx| match editing {
                    Some(id) if apply_to_series => s.update_transaction_and_series(id, input, cx),
                    Some(id) => s.update_transaction(id, input, repeat, cx),
                    None => s.add_transaction(input, repeat, cx),
                });
                self.reset_form(window, cx);
            }
            Err(message) => {
                self.form_error = Some(message.into());
                cx.notify();
            }
        }
    }

    fn start_edit(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let Some(t) = state
            .transactions
            .iter()
            .chain(&state.pending)
            .find(|t| t.id == id)
            .cloned()
        else {
            return;
        };
        // A payment needing its amount starts with an empty amount, showing
        // the estimate, so the actual amount is typed in.
        self.editing_estimate = t.amount_pending.then_some(t.amount);
        let (amount, placeholder) = match self.editing_estimate {
            Some(estimate) => (String::new(), format!("Est. {}", estimate.to_plain())),
            None => (t.amount.to_plain(), "0.00".to_string()),
        };
        self.editing = Some(id);
        // Keep focus inside the page so Esc reaches `cancel_edit`.
        self.amount.update(cx, |i, cx| i.focus(window, cx));
        self.editing_series = t
            .recurring_id
            .filter(|id| self.state.read(cx).recurring(*id).is_some());
        self.apply_to_series = false;
        self.repeat = false;
        self.form_error = None;
        self.date
            .update(cx, |picker, cx| picker.set_date(t.date, window, cx));
        self.amount.update(cx, |i, cx| {
            i.set_value(amount, window, cx);
            i.set_placeholder(placeholder, window, cx);
        });
        self.note
            .update(cx, |i, cx| i.set_value(t.note, window, cx));
        self.category.update(cx, |s, cx| match t.category_id {
            Some(id) => s.set_selected_value(&id, window, cx),
            None => s.set_selected_index(None, window, cx),
        });
        self.payment_method
            .update(cx, |s, cx| match t.payment_method_id {
                Some(id) => s.set_selected_value(&id, window, cx),
                None => s.set_selected_index(None, window, cx),
            });
        cx.notify();
    }

    /// Open a payment that needs its amount, showing its month if needed,
    /// with the cursor in the Amount field.
    fn edit_pending(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let Some(t) = state.pending.iter().find(|t| t.id == id) else {
            return;
        };
        let month = Month::containing(t.date);
        if !state.all_time && state.month != month {
            self.state.update(cx, |s, cx| s.set_month(month, cx));
        }
        self.start_edit(id, window, cx);
    }

    /// Start a new entry with the cursor in the Amount field, dropping any
    /// edit in progress.
    pub fn new_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.reset_form(window, cx);
        } else {
            self.amount.update(cx, |i, cx| i.focus(window, cx));
        }
    }

    /// Put the cursor in the search box.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.focus(window, cx));
    }

    /// Esc: cancel the edit in progress. Does nothing when adding.
    fn cancel_edit(&mut self, _: &CancelEdit, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.reset_form(window, cx);
        }
    }

    /// Delete a transaction and offer to undo it, replacing any earlier undo.
    fn delete(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(transaction) = self
            .state
            .read(cx)
            .transactions
            .iter()
            .find(|t| t.id == id)
            .cloned()
        else {
            return;
        };
        if self.editing == Some(id) {
            self.reset_form(window, cx);
        }
        self.state.update(cx, |s, cx| s.delete_transaction(id, cx));
        if self.state.read(cx).error.is_some() {
            return;
        }
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_TIMEOUT).await;
            this.update(cx, |this, cx| this.dismiss_undo(cx)).ok();
        });
        self.deleted = Some(Deleted {
            transaction,
            _timer: timer,
        });
        // So ⌘Z reaches this page rather than a text input.
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn undo_delete(&mut self, _: &UndoDelete, _: &mut Window, cx: &mut Context<Self>) {
        let Some(deleted) = self.deleted.take() else {
            return;
        };
        self.state
            .update(cx, |s, cx| s.restore_transaction(deleted.transaction, cx));
        cx.notify();
    }

    fn dismiss_undo(&mut self, cx: &mut Context<Self>) {
        self.deleted = None;
        cx.notify();
    }

    /// Clear the form for the next entry. Date, category and payment method
    /// are kept when adding, since consecutive entries often share them.
    fn reset_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            let date = self.month.default_entry_date();
            self.date
                .update(cx, |picker, cx| picker.set_date(date, window, cx));
        }
        self.editing_series = None;
        self.apply_to_series = false;
        self.repeat = false;
        self.repeat_varies = false;
        if self.editing_estimate.take().is_some() {
            self.amount
                .update(cx, |i, cx| i.set_placeholder("0.00", window, cx));
        }
        self.repeat_end.update(cx, |picker, cx| {
            picker.set_date(Date::Single(None), window, cx)
        });
        self.form_error = None;
        self.amount.update(cx, |i, cx| i.set_value("", window, cx));
        self.note.update(cx, |i, cx| i.set_value("", window, cx));
        self.amount.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    fn render_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.editing.is_some();
        let income = self.income_selected(cx);
        card(cx)
            .flex_none()
            .gap_3()
            .p_4()
            .when(editing, |this| {
                this.border_color(cx.theme().primary.opacity(0.6))
            })
            .child(card_title(if editing {
                "Edit transaction"
            } else {
                "Add transaction"
            }))
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        field(
                            "Amount",
                            hint("amount", "New transaction (⌘N)", text_input(&self.amount)),
                            cx,
                        )
                        .w(px(120.)),
                    )
                    .child(
                        field(
                            "Category",
                            Select::new(&self.category)
                                .placeholder("Choose a category")
                                .search_placeholder("Search categories"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        field(
                            "Payment method",
                            Select::new(&self.payment_method)
                                .placeholder(if income {
                                    "Not used for income"
                                } else {
                                    "None"
                                })
                                .search_placeholder("Search payment methods")
                                .cleanable(true)
                                .disabled(income),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        field(
                            "Date",
                            DatePicker::new(&self.date).presets(date_presets()),
                            cx,
                        )
                        .w(px(190.)),
                    ),
            )
            .child(self.render_repeat(cx))
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .child(field("Note", text_input(&self.note), cx).flex_1())
                    .when(editing, |this| {
                        this.child(
                            Button::new("cancel")
                                .ghost()
                                .label("Cancel")
                                .tooltip("Cancel (Esc)")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.reset_form(window, cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("submit")
                            .primary()
                            .label(if editing { "Save" } else { "Add" })
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .when_some(self.editing_estimate, |this, estimate| {
                let message = if estimate.0 == 0 {
                    "Enter the actual amount from the bill.".to_string()
                } else {
                    format!(
                        "Enter the actual amount from the bill. It was estimated at {estimate}."
                    )
                };
                this.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().warning)
                        .child(message),
                )
            })
            .when_some(self.form_error.clone(), |this, error| {
                this.child(div().text_sm().text_color(cx.theme().danger).child(error))
            })
    }

    /// "Repeat" for a transaction that isn't recurring yet, or "Use for later
    /// payments too" when editing a payment of a recurring transaction.
    fn render_repeat(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let row = h_flex().gap_3().items_center().min_h(px(32.));
        if let Some(series) = self.editing_series {
            let state = self.state.read(cx);
            let editing = self.editing.and_then(|id| {
                state
                    .transactions
                    .iter()
                    .chain(&state.pending)
                    .find(|t| t.id == id)
            });
            let series = state.recurring(series);
            let schedule = series
                .map(|r| r.schedule_label().to_lowercase())
                .unwrap_or_default();
            let varies = series
                .zip(editing.and_then(|t| t.occurrence))
                .is_some_and(|(r, month)| r.amount_in(month).is_none());
            let hint = if varies {
                format!(
                    "Repeats {schedule}; the amount varies. Checking this sets a fixed amount \
                     from this payment on."
                )
            } else {
                format!("Repeats {schedule}. Payments already added won't change.")
            };
            return row
                .child(
                    Checkbox::new("apply-to-series")
                        .label("Use for later payments too")
                        .tooltip(
                            "Later payments of this recurring transaction get this amount, \
                             category, payment method and note.",
                        )
                        .checked(self.apply_to_series)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.apply_to_series = *checked;
                            cx.notify();
                        })),
                )
                .child(
                    truncated_text("series-hint", hint)
                        .flex_1()
                        .text_sm()
                        .text_color(muted),
                );
        }
        row.child(
            Checkbox::new("repeat")
                .label("Repeat")
                .checked(self.repeat)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.repeat = *checked;
                    cx.notify();
                })),
        )
        .when(self.repeat, |this| {
            this.child(div().w(px(160.)).child(Select::new(&self.frequency)))
                .child(div().text_sm().text_color(muted).child("last payment"))
                .child(
                    div().w(px(170.)).child(
                        DatePicker::new(&self.repeat_end)
                            .placeholder("Never")
                            .cleanable(true),
                    ),
                )
                .child(
                    Checkbox::new("repeat-varies")
                        .label("Amount varies")
                        .tooltip(
                            "For bills like utilities: later payments are added with an \
                             estimate, and you're reminded to enter the actual amount once \
                             each one's date passes.",
                        )
                        .checked(self.repeat_varies)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.repeat_varies = *checked;
                            cx.notify();
                        })),
                )
        })
    }

    /// Payments whose amount varies and whose date has passed, each with a
    /// button to enter the actual amount.
    fn render_pending(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let state = self.state.read(cx);
        if state.pending.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let title = match state.pending.len() {
            1 => "1 bill needs its actual amount".to_string(),
            n => format!("{n} bills need their actual amounts"),
        };
        let rows: Vec<AnyElement> = state
            .pending
            .iter()
            .map(|t| {
                let id = t.id;
                let category = t
                    .category_id
                    .and_then(|id| state.category(id))
                    .map_or(UNASSIGNED.to_string(), |c| c.name.clone());
                let estimate = if t.amount.0 == 0 {
                    "No estimate".to_string()
                } else {
                    format!("Est. {}", t.amount)
                };
                h_flex()
                    .gap_4()
                    .py_1()
                    .items_center()
                    .text_sm()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .w(px(100.))
                            .text_color(theme.muted_foreground)
                            .child(t.date.format("%b %-d, %Y").to_string()),
                    )
                    .child(
                        truncated_text(
                            SharedString::from(format!("pending-category-{id}")),
                            category,
                        )
                        .w(px(160.)),
                    )
                    .child(
                        truncated_text(
                            SharedString::from(format!("pending-note-{id}")),
                            t.note.clone(),
                        )
                        .flex_1(),
                    )
                    .child(
                        div()
                            .w(px(110.))
                            .text_right()
                            .font_features(tabular_figures())
                            .text_color(theme.muted_foreground)
                            .child(estimate),
                    )
                    .child(
                        Button::new(SharedString::from(format!("enter-amount-{id}")))
                            .primary()
                            .compact()
                            .label("Enter amount")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.edit_pending(id, window, cx)
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        Some(
            v_flex()
                .flex_none()
                .gap_1()
                .px_4()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(theme.warning)
                .bg(theme.warning.opacity(0.08))
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .children(rows),
        )
    }

    /// "2 recurring transactions due in October · Review · Add all", with
    /// each due payment listed when expanded.
    fn render_due(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let state = self.state.read(cx);
        if state.all_time || (state.due.is_empty() && state.skipped == 0) {
            return None;
        }
        let theme = cx.theme();
        let count = state.due.len();
        let title = if count == 0 {
            format!(
                "{} skipped in {}",
                recurring_label(state.skipped),
                state.month.label()
            )
        } else {
            format!("{} due in {}", recurring_label(count), state.month.label())
        };
        let header = h_flex()
            .gap_2()
            .items_center()
            .child(div().text_color(theme.primary).child("↻"))
            .child(card_title(title).flex_1())
            .when(state.skipped > 0, |this| {
                this.child(
                    Button::new("unskip")
                        .ghost()
                        .compact()
                        .label(if count == 0 {
                            "Show again".to_string()
                        } else {
                            format!("Show {} skipped", state.skipped)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.update(cx, |s, cx| s.unskip_all(cx));
                        })),
                )
            })
            .when(count > 0, |this| {
                this.child(
                    Button::new("review-due")
                        .ghost()
                        .compact()
                        .label(if self.due_expanded { "Hide" } else { "Review" })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.due_expanded = !this.due_expanded;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("add-all-due")
                        .primary()
                        .compact()
                        .label("Add all")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let due = this.state.read(cx).due.clone();
                            this.state.update(cx, |s, cx| s.add_due(due, cx));
                        })),
                )
            });

        let rows: Vec<AnyElement> = if self.due_expanded {
            state
                .due
                .iter()
                .map(|due| self.render_due_row(state, due, cx))
                .collect()
        } else {
            Vec::new()
        };
        Some(callout(theme.primary, cx).child(header).children(rows))
    }

    fn render_due_row(
        &self,
        state: &AppState,
        due: &DueTransaction,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = due.recurring_id;
        let series = state.recurring(id);
        let category = series
            .and_then(|r| r.category_id)
            .and_then(|id| state.category(id))
            .map_or(UNASSIGNED.to_string(), |c| c.name.clone());
        let note = series.map(|r| r.note.clone()).unwrap_or_default();
        let add = due.clone();
        let skip = due.clone();
        h_flex()
            .gap_4()
            .py_1()
            .items_center()
            .text_sm()
            .border_t_1()
            .border_color(theme.border)
            .child(
                div()
                    .w(px(100.))
                    .text_color(theme.muted_foreground)
                    .child(due.date.format("%b %-d, %Y").to_string()),
            )
            .child(
                truncated_text(SharedString::from(format!("due-category-{id}")), category)
                    .w(px(160.)),
            )
            .child(truncated_text(SharedString::from(format!("due-note-{id}")), note).flex_1())
            .child(
                div()
                    .w(px(110.))
                    .text_right()
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(tabular_figures())
                    .when(due.estimated, |this| {
                        this.text_color(theme.muted_foreground)
                    })
                    .child(match (due.estimated, due.amount) {
                        (false, amount) => amount.to_string(),
                        (true, Money(0)) => "Varies".to_string(),
                        (true, amount) => format!("≈ {amount}"),
                    }),
            )
            .child(
                Button::new(SharedString::from(format!("add-due-{id}")))
                    .outline()
                    .compact()
                    .label("Add")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let add = add.clone();
                        this.state.update(cx, |s, cx| s.add_due(vec![add], cx));
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("skip-due-{id}")))
                    .ghost()
                    .compact()
                    .label("Skip")
                    .tooltip("Don't add this month's payment")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.update(cx, |s, cx| s.skip_due(&skip, cx));
                    })),
            )
            .into_any_element()
    }

    /// Search box, category filter and the month / all time toggle.
    fn render_filters(&self, filter: &Filter, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let all_time = state.all_time;
        h_flex()
            .gap_3()
            .items_center()
            .child(hint("search", "Search (⌘F)", text_input(&self.search)).flex_1())
            // Select fills its parent, so size a wrapper rather than the Select.
            .child(
                div().w(px(200.)).child(
                    Select::new(&self.category_filter)
                        .placeholder("All categories")
                        .search_placeholder("Search categories")
                        .cleanable(true),
                ),
            )
            .child(
                ButtonGroup::new("scope")
                    .outline()
                    .child(
                        Button::new("scope-month")
                            .label(state.month.label())
                            .selected(!all_time),
                    )
                    .child(
                        Button::new("scope-all")
                            .label("All time")
                            .selected(all_time),
                    )
                    .on_click(cx.listener(|this, clicks: &Vec<usize>, _, cx| {
                        let all_time = clicks.contains(&1);
                        this.state.update(cx, |s, cx| s.set_all_time(all_time, cx));
                    })),
            )
            .when(filter.is_active(), |this| {
                this.child(
                    Button::new("clear-filters")
                        .ghost()
                        .label("Clear")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.clear_filters(window, cx)),
                        ),
                )
            })
    }

    /// A clickable column header showing an arrow when the list is sorted by it.
    fn render_header_cell(
        &self,
        column: SortColumn,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let arrow = (self.sort.column == column).then_some(if self.sort.descending {
            "▼"
        } else {
            "▲"
        });
        h_flex()
            .id(label)
            .gap_1()
            .cursor_pointer()
            .hover(|this| this.text_color(cx.theme().foreground))
            .when(column == SortColumn::Amount, |this| this.justify_end())
            .child(label)
            .children(arrow.map(|a| div().text_xs().child(a)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sort = this.sort.toggle(column);
                cx.notify();
            }))
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_4()
            .px_3()
            .py_2()
            .items_center()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(
                self.render_header_cell(SortColumn::Date, "DATE", cx)
                    .w(px(100.)),
            )
            .child(
                self.render_header_cell(SortColumn::Category, "CATEGORY", cx)
                    .w(px(160.)),
            )
            .child(
                self.render_header_cell(SortColumn::PaymentMethod, "PAYMENT METHOD", cx)
                    .w(px(140.)),
            )
            .child(
                self.render_header_cell(SortColumn::Note, "NOTE", cx)
                    .flex_1(),
            )
            .child(
                self.render_header_cell(SortColumn::Amount, "AMOUNT", cx)
                    .w(px(110.)),
            )
            .child(div().w(ACTIONS_WIDTH))
    }

    /// One transaction. `show_date` is false under a day heading.
    fn render_row(
        &self,
        state: &AppState,
        t: &Transaction,
        show_date: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = t.id;
        let category = t.category_id.and_then(|id| state.category(id));
        let is_income = state.kind_of(t) == Some(CategoryKind::Income);
        let selected = self.editing == Some(id);
        h_flex()
            .id(SharedString::from(format!("row-{id}")))
            .gap_4()
            .px_3()
            .py_2()
            .items_center()
            .border_t_1()
            .border_color(theme.border.opacity(0.6))
            .cursor_pointer()
            .hover(|this| this.bg(theme.list_hover))
            .when(selected, |this| this.bg(theme.list_active))
            .on_click(cx.listener(move |this, _, window, cx| this.start_edit(id, window, cx)))
            .child(
                div()
                    .w(px(100.))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .when(show_date, |this| {
                        this.child(t.date.format("%b %-d, %Y").to_string())
                    }),
            )
            .child(match category {
                Some(c) => truncated_text("category", c.name.clone()).w(px(160.)),
                None => truncated_text("category", UNASSIGNED)
                    .w(px(160.))
                    .italic()
                    .text_color(theme.muted_foreground),
            })
            .child(
                match t.payment_method_id.and_then(|id| state.payment_method(id)) {
                    Some(p) => truncated_text("payment-method", p.name.clone()),
                    None if t.previous_payment_method.is_some() => {
                        truncated_text("payment-method", UNASSIGNED).italic()
                    }
                    None => truncated_text("payment-method", ""),
                }
                .w(px(140.))
                .text_sm()
                .text_color(theme.muted_foreground),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .when(t.recurring_id.is_some(), |this| {
                        this.child(
                            div()
                                .id("recurring")
                                .flex_none()
                                .text_color(theme.primary)
                                .child("↻")
                                .tooltip(|window, cx| Tooltip::new("Recurring").build(window, cx)),
                        )
                    })
                    .child(truncated_text("note", t.note.clone())),
            )
            .child(
                div()
                    .w(px(110.))
                    .text_right()
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(tabular_figures())
                    .text_color(if t.amount_pending {
                        theme.muted_foreground
                    } else {
                        amount_color(is_income, cx)
                    })
                    .child(format!(
                        "{}{}",
                        if t.amount_pending { "≈ " } else { "" },
                        signed_amount(t.amount, is_income)
                    )),
            )
            .child(
                h_flex().w(ACTIONS_WIDTH).justify_end().gap_1().child(
                    Button::new(SharedString::from(format!("delete-{id}")))
                        .ghost()
                        .compact()
                        .label("Delete")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            // Don't also open the row for editing.
                            cx.stop_propagation();
                            this.delete(id, window, cx);
                        })),
                ),
            )
            .into_any_element()
    }

    /// "Today · Fri, Nov 14" above a day's transactions, with the day's net.
    fn render_day_heading(
        &self,
        state: &AppState,
        day: &[&Transaction],
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let date = day[0].date;
        let today = Local::now().date_naive();
        let mut label = if date.year() == today.year() {
            date.format("%a, %b %-d").to_string()
        } else {
            date.format("%a, %b %-d, %Y").to_string()
        };
        if date == today {
            label = format!("Today · {label}");
        } else if Some(date) == today.checked_sub_days(Days::new(1)) {
            label = format!("Yesterday · {label}");
        }
        let net: i64 = day
            .iter()
            .map(|t| {
                if state.kind_of(t) == Some(CategoryKind::Income) {
                    t.amount.0
                } else {
                    -t.amount.0
                }
            })
            .sum();
        h_flex()
            .px_3()
            .pt_3()
            .pb_1()
            .border_t_1()
            .border_color(theme.border.opacity(0.6))
            .bg(theme.list_head)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground)
            .child(div().flex_1().child(label.to_uppercase()))
            .child(
                div()
                    .pr(ACTIONS_WIDTH + px(16.))
                    .font_features(tabular_figures())
                    .child(signed_amount(Money(net.abs()), net >= 0)),
            )
            .into_any_element()
    }

    fn render_list(&self, filter: &Filter, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let mut transactions: Vec<&Transaction> = state
            .transactions
            .iter()
            .filter(|t| filter.matches(state, t))
            .collect();
        // Stable, so ties keep the loaded newest-first order.
        transactions.sort_by(|a, b| self.sort.compare(state, a, b));
        let totals = ListTotals::of(transactions.iter().copied(), |t| state.kind_of(t));
        // Sorted by date, the list reads as days under headings.
        let rows: Vec<AnyElement> = if self.sort.column == SortColumn::Date {
            transactions
                .chunk_by(|a, b| a.date == b.date)
                .flat_map(|day| {
                    std::iter::once(self.render_day_heading(state, day, cx))
                        .chain(day.iter().map(|t| self.render_row(state, t, false, cx)))
                })
                .collect()
        } else {
            transactions
                .iter()
                .map(|t| self.render_row(state, t, true, cx))
                .collect()
        };

        let empty_message = if filter.is_active() {
            "No transactions match."
        } else if state.all_time {
            "No transactions yet."
        } else {
            "No transactions this month yet."
        };
        let empty = rows.is_empty();
        v_flex()
            .id("transactions-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .children(rows)
            .when(empty, |this| {
                this.child(
                    div()
                        .p_6()
                        .text_center()
                        .text_color(cx.theme().muted_foreground)
                        .child(empty_message),
                )
            })
            .child(
                h_flex()
                    .p_3()
                    .gap_3()
                    .border_t_1()
                    .border_color(cx.theme().border.opacity(0.6))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(totals.count_label())
                    .when(!empty, |this| {
                        this.child(format!("Income {}", totals.income))
                            .child(format!("Expenses {}", totals.expenses))
                            .child("Click a transaction to edit it.")
                    }),
            )
    }
}

impl TransactionsView {
    /// "Deleted Groceries · $60.00 · Undo" after deleting a transaction.
    fn render_undo_bar(&self, deleted: &Deleted, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let t = &deleted.transaction;
        let category = match t.category_id.and_then(|id| state.category(id)) {
            Some(c) => c.name.clone(),
            None => UNASSIGNED.to_string(),
        };
        let mut description = format!("Deleted {category} · {}", t.amount);
        if !t.note.trim().is_empty() {
            description.push_str(&format!(" · {}", t.note.trim()));
        }
        h_flex()
            .flex_none()
            .gap_3()
            .px_4()
            .py_2()
            .items_center()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_md()
            .child(truncated_text("undo-description", description).flex_1())
            .child(
                Button::new("undo-delete")
                    .primary()
                    .compact()
                    .label("Undo")
                    .tooltip("Undo (⌘Z)")
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.undo_delete(&UndoDelete, window, cx)
                        }),
                    ),
            )
            .child(
                Button::new("dismiss-undo")
                    .ghost()
                    .compact()
                    .label("Dismiss")
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss_undo(cx))),
            )
    }
}

impl Render for TransactionsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.filter(cx);
        v_flex()
            .size_full()
            .px_6()
            .pt_1()
            .pb_6()
            .gap_4()
            .track_focus(&self.focus_handle)
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::undo_delete))
            .on_action(cx.listener(Self::cancel_edit))
            .children(self.render_pending(cx))
            .children(self.render_due(cx))
            .child(self.render_form(cx))
            .child(self.render_filters(&filter, cx))
            .child(
                card(cx)
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_header(cx))
                    .child(self.render_list(&filter, cx)),
            )
            .when_some(self.deleted.as_ref(), |this, deleted| {
                this.child(self.render_undo_bar(deleted, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppState, CategoryKind, Filter, Money, Month, TransactionInput, UNASSIGNED_FILTER,
    };
    use crate::db::Db;

    /// A state holding this month's transactions: groceries paid by Visa
    /// noted "Plumber", dining out with no note, and one unassigned.
    fn state() -> AppState {
        let db = Db::open_in_memory().unwrap();
        let category = |name: &str| {
            db.categories()
                .unwrap()
                .into_iter()
                .find(|c| c.name == name)
                .unwrap()
                .id
        };
        let visa = db.add_payment_method("Visa").unwrap();
        let removed = db.add_category("Pets", CategoryKind::Expense).unwrap();
        let add = |category_id, payment_method_id, note: &str| {
            db.add_transaction(&TransactionInput {
                date: Month::current().first_day(),
                amount: Money(1000),
                category_id,
                payment_method_id,
                note: note.into(),
            })
            .unwrap();
        };
        add(category("Groceries"), Some(visa), "Plumber");
        add(category("Dining Out"), None, "");
        add(removed, None, "vet");
        db.delete_category(removed).unwrap();
        AppState::new(db)
    }

    fn notes(state: &AppState, query: &str, category: Option<i64>) -> Vec<String> {
        let filter = Filter {
            query: query.into(),
            category,
        };
        let mut notes: Vec<String> = state
            .transactions
            .iter()
            .filter(|t| filter.matches(state, t))
            .map(|t| t.note.clone())
            .collect();
        notes.sort();
        notes
    }

    #[test]
    fn search_matches_note_category_and_payment_method() {
        let state = state();
        assert_eq!(notes(&state, "", None), ["", "Plumber", "vet"]);
        assert_eq!(notes(&state, "plumb", None), ["Plumber"]);
        assert_eq!(notes(&state, "dining", None), [""]);
        assert_eq!(notes(&state, "visa", None), ["Plumber"]);
        assert_eq!(notes(&state, "unassigned", None), ["vet"]);
        assert!(notes(&state, "rent", None).is_empty());
    }

    #[test]
    fn category_filter_narrows_the_search() {
        let state = state();
        let groceries = state
            .categories
            .iter()
            .find(|c| c.name == "Groceries")
            .unwrap()
            .id;
        assert_eq!(notes(&state, "", Some(groceries)), ["Plumber"]);
        assert!(notes(&state, "dining", Some(groceries)).is_empty());
        assert_eq!(notes(&state, "", Some(UNASSIGNED_FILTER)), ["vet"]);
    }
}
