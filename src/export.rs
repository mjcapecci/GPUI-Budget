use crate::model::{Category, CategoryKind, PaymentMethod, Transaction};

/// Column headings of the transactions CSV.
const HEADER: [&str; 6] = [
    "Date",
    "Type",
    "Amount",
    "Category",
    "Payment method",
    "Note",
];

/// Renders transactions as CSV for a spreadsheet: one row per transaction
/// in the given order, with dates as `YYYY-MM-DD` and amounts as plain
/// numbers such as `1234.50`. Unassigned transactions keep the names of
/// the category and payment method they were removed from.
pub fn transactions_csv(
    transactions: &[Transaction],
    categories: &[Category],
    payment_methods: &[PaymentMethod],
) -> String {
    let mut out = String::new();
    push_row(&mut out, &HEADER);
    for t in transactions {
        let category = t
            .category_id
            .and_then(|id| categories.iter().find(|c| c.id == id));
        let (kind, category_name) = match (category, &t.previous_category) {
            (Some(c), _) => (Some(c.kind), c.name.as_str()),
            (None, Some(p)) => (Some(p.kind), p.name.as_str()),
            (None, None) => (None, ""),
        };
        let kind = match kind {
            Some(CategoryKind::Income) => "Income",
            Some(CategoryKind::Expense) => "Expense",
            None => "",
        };
        let method = t
            .payment_method_id
            .and_then(|id| payment_methods.iter().find(|p| p.id == id))
            .map(|p| p.name.as_str())
            .or(t.previous_payment_method.as_deref())
            .unwrap_or("");
        let cents = t.amount.0;
        let amount = format!(
            "{}{}.{:02}",
            if cents < 0 { "-" } else { "" },
            cents.unsigned_abs() / 100,
            cents.unsigned_abs() % 100
        );
        push_row(
            &mut out,
            &[
                &t.date.to_string(),
                kind,
                &amount,
                category_name,
                method,
                &t.note,
            ],
        );
    }
    out
}

fn push_row(out: &mut String, fields: &[&str]) {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if field.contains([',', '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&field.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::model::{Money, PreviousCategory};

    fn transaction(id: i64, cents: i64, category_id: Option<i64>, note: &str) -> Transaction {
        Transaction {
            id,
            date: NaiveDate::from_ymd_opt(2026, 3, 5).unwrap(),
            amount: Money(cents),
            category_id,
            note: note.into(),
            previous_category: None,
            payment_method_id: None,
            previous_payment_method: None,
            recurring_id: None,
            occurrence: None,
            amount_pending: false,
        }
    }

    fn category(id: i64, name: &str, kind: CategoryKind) -> Category {
        Category {
            id,
            name: name.into(),
            kind,
        }
    }

    #[test]
    fn writes_header_and_rows() {
        let categories = [category(1, "Groceries", CategoryKind::Expense)];
        let methods = [PaymentMethod {
            id: 2,
            name: "Visa".into(),
        }];
        let mut t = transaction(1, 123_450, Some(1), "Weekly shop");
        t.payment_method_id = Some(2);
        let csv = transactions_csv(&[t], &categories, &methods);
        assert_eq!(
            csv,
            "Date,Type,Amount,Category,Payment method,Note\r\n\
             2026-03-05,Expense,1234.50,Groceries,Visa,Weekly shop\r\n"
        );
    }

    #[test]
    fn empty_export_is_just_the_header() {
        assert_eq!(
            transactions_csv(&[], &[], &[]),
            "Date,Type,Amount,Category,Payment method,Note\r\n"
        );
    }

    #[test]
    fn quotes_commas_quotes_and_newlines() {
        let categories = [category(1, "Pay", CategoryKind::Income)];
        let t = transaction(1, 5, Some(1), "a, \"b\"\nc");
        let csv = transactions_csv(&[t], &categories, &[]);
        assert!(csv.ends_with("2026-03-05,Income,0.05,Pay,,\"a, \"\"b\"\"\nc\"\r\n"));
    }

    #[test]
    fn unassigned_keep_previous_names() {
        let mut t = transaction(1, 1000, None, "");
        t.previous_category = Some(PreviousCategory {
            name: "Old".into(),
            kind: CategoryKind::Expense,
        });
        t.previous_payment_method = Some("Amex".into());
        let csv = transactions_csv(&[t], &[], &[]);
        assert!(csv.ends_with("2026-03-05,Expense,10.00,Old,Amex,\r\n"));
    }
}
