//! The lists Java sends, one text each: a record per product or
//! transaction, its fields in a fixed order. A record that does not read
//! is dropped with a warning, never a panic (a panic across JNI aborts the
//! process).

use log::warn;

use crate::{Product, Transaction};

/// Between one record and the next.
pub(crate) const RECORD: char = '\u{1e}';
/// Between one field and the next.
pub(crate) const FIELD: char = '\u{1f}';

/// The records of `text` that read with `read`, given each record's
/// fields, and whether every one did; one that does not is dropped with a
/// warning naming `what`.
fn records<T>(text: &str, what: &str, read: impl Fn(&[&str]) -> Option<T>) -> (Vec<T>, bool) {
    let mut complete = true;
    let values = text
        .split(RECORD)
        .filter(|record| !record.is_empty())
        .filter_map(|record| {
            let fields: Vec<&str> = record.split(FIELD).collect();
            let value = read(&fields);
            if value.is_none() {
                warn!("STORE a {what} record does not read, dropped");
                complete = false;
            }
            value
        })
        .collect();
    (values, complete)
}

/// The products of `Store.java`'s text: per record the id, the printed
/// price, the price in micros and the currency.
pub fn decode_products(text: &str) -> Vec<Product> {
    let (products, _) = records(text, "product", |fields| match fields {
        [id, price, micros, currency] if !id.is_empty() => Some(Product {
            id: id.to_string(),
            price: price.to_string(),
            micros: micros.parse().ok()?,
            currency: currency.to_string(),
        }),
        _ => None,
    });
    products
}

/// The transactions of `Store.java`'s text (per record the id, the
/// product and the purchase time in Unix milliseconds) and whether every
/// record read: a list missing one of its purchases must not say that
/// purchase left it.
pub fn decode_ledger(text: &str) -> (Vec<Transaction>, bool) {
    records(text, "transaction", |fields| match fields {
        [id, product, at] if !id.is_empty() => Some(Transaction {
            id: id.to_string(),
            product: product.to_string(),
            purchased_at_ms: at.parse().ok()?,
        }),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_with_spaces_and_symbols_survives_the_codec() {
        let text = "pack_a\u{1f}R$\u{a0}4,99\u{1f}4990000\u{1f}BRL";
        assert_eq!(
            decode_products(text),
            vec![Product {
                id: "pack_a".into(),
                price: "R$\u{a0}4,99".into(),
                micros: 4_990_000,
                currency: "BRL".into(),
            }]
        );
    }

    #[test]
    fn every_product_of_the_text_comes_in_order() {
        let text = format!("a{FIELD}1{FIELD}1{FIELD}USD{RECORD}b{FIELD}2{FIELD}2{FIELD}EUR");
        let ids: Vec<String> = decode_products(&text).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn a_broken_record_is_skipped() {
        let text = "GPA.1\u{1f}pack_a\u{1f}1700000000000\u{1e}GPA.2\u{1f}pack_a";
        assert_eq!(decode_ledger(text).0.len(), 1);
    }

    /// A list missing a purchase it holds would read as a refund.
    #[test]
    fn a_ledger_with_a_broken_record_is_incomplete() {
        let whole = format!("GPA.1{FIELD}pack_a{FIELD}1700000000000");
        assert!(decode_ledger(&whole).1, "every record read");
        let broken = format!("{whole}{RECORD}GPA.2{FIELD}pack_a");
        let (transactions, complete) = decode_ledger(&broken);
        assert_eq!(transactions.len(), 1);
        assert!(!complete);
        assert!(decode_ledger("").1, "an empty list is whole");
    }

    #[test]
    fn a_ledger_keeps_each_transaction() {
        let text = format!("GPA.1{FIELD}pack_a{FIELD}1700000000000");
        assert_eq!(
            decode_ledger(&text).0,
            vec![Transaction {
                id: "GPA.1".into(),
                product: "pack_a".into(),
                purchased_at_ms: 1_700_000_000_000,
            }]
        );
    }

    #[test]
    fn a_number_that_does_not_read_drops_its_record() {
        let products = format!("a{FIELD}R$ 1{FIELD}many{FIELD}BRL");
        assert!(decode_products(&products).is_empty());
        let ledger = format!("GPA.1{FIELD}a{FIELD}yesterday");
        assert!(decode_ledger(&ledger).0.is_empty());
    }

    #[test]
    fn a_record_with_an_empty_id_is_skipped() {
        let ledger = format!("{FIELD}a{FIELD}1");
        assert!(decode_ledger(&ledger).0.is_empty());
        let products = format!("{FIELD}R$ 1{FIELD}1{FIELD}BRL");
        assert!(decode_products(&products).is_empty());
    }

    #[test]
    fn an_empty_list_is_empty() {
        assert!(decode_ledger("").0.is_empty());
        assert!(decode_products("").is_empty());
    }
}
