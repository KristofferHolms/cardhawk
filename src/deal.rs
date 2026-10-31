use rusqlite::Connection;

use crate::db::{self, Candidate};
use crate::ebay::Item;
use crate::matcher;
use crate::money::{self, Deal, Money};

#[derive(Debug)]
pub struct Alert<'a> {
    pub item: &'a Item,
    pub card: Candidate,
    pub deal: Deal,
}

pub fn find_deals<'a>(
    conn: &Connection,
    rules: &Money,
    items: &'a [Item],
) -> rusqlite::Result<Vec<Alert<'a>>> {
    let mut alerts = Vec::new();
    for item in items {
        if matcher::rejection(&item.title).is_some() {
            continue;
        }
        let Some(number) = matcher::card_number(&item.title) else {
            continue;
        };
        let candidates = db::cards_by_number(conn, number.number, number.total)?;
        let card = matcher::pick(&item.title, &candidates);
        let Some(&first) = card.first() else {
            continue;
        };
        let prices = db::trend_and_avg30(conn, card.iter().map(|c| c.id_product))?;
        let Some(reference) =
            money::reference_eur(&prices).and_then(|eur| rules.to_dkk(eur, "EUR"))
        else {
            continue;
        };
        let Some(cost) = item.cost_dkk(rules) else {
            continue;
        };
        let Some(deal) = rules.deal(cost, reference) else {
            continue;
        };
        if db::was_alerted(conn, &item.item_id)? {
            continue;
        }
        alerts.push(Alert {
            item,
            card: first.clone(),
            deal,
        });
    }
    Ok(alerts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cardmarket::{PriceGuideFile, ProductFile};
    use crate::tcgdex::{Card, Set};

    /// Charizard "4" in a 165-card set, products 273699 (€90 avg30) and 660224 (€3000).
    fn db_with_charizard() -> Connection {
        let mut conn = db::open(":memory:").unwrap();
        let set: Set =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_set_sv03.5.json")).unwrap();
        let card: Card =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_base1-4.json"))
                .unwrap();
        db::insert_tcgdex_set(&mut conn, &set, &[card]).unwrap();

        let guide: PriceGuideFile = serde_json::from_str(
            r#"{"createdAt": "x", "priceGuides": [
                {"idProduct": 273699, "trend": 100.0, "avg30": 90.0},
                {"idProduct": 660224, "trend": 3000.0, "avg30": 2800.0}
            ]}"#,
        )
        .unwrap();
        let products: ProductFile =
      serde_json::from_str(
          r#"{"createdAt": "x", "products": [
              {"idProduct": 273699, "name": "Charizard [Energy Burn | Fire Spin]", "idExpansion": 1523, "idMetacard": 1},
              {"idProduct": 660224, "name": "Charizard [Energy Burn | Fire Spin]", "idExpansion": 1523, "idMetacard": 1}
          ]}"#,
      )
      .unwrap();

        db::replace_cardmarket(&mut conn, &guide, &products).unwrap();
        conn
    }

    fn item(title: &str, price_dkk: &str) -> Item {
        serde_json::from_value(serde_json::json!({
            "itemId": format!("v1|{title}|0"),
            "title": title,
            "price": {"value": price_dkk, "currency": "DKK"},
            "shippingOptions": [{"shippingCost": {"value": "20.00", "currency": "DKK"}}],
            "itemWebUrl": "https://www.ebay.com/itm/1",
            "itemLocation": {"country": "DE"},
            "itemCreationDate": "2026-10-31T13:39:00.000Z"
        }))
        .unwrap()
    }

    fn rules() -> Money {
        toml::from_str::<crate::config::Config>(include_str!("../config.example.toml"))
            .unwrap()
            .money
    }

    #[test]
    fn finds_underpriced_card_against_lowest_reference() {
        let conn = db_with_charizard();
        // Reference: lowest price €90 * 7.46 = 671.40 DKK. Cost 300 + 20 = 320 DKK.
        let items = [item("Charizard 4/165 Holo Rare NM", "300.00")];
        let alerts = find_deals(&conn, &rules(), &items).unwrap();

        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].card.name, "Charizard");
        assert!((alerts[0].deal.reference_dkk - 671.40).abs() < 0.01);
        assert!((alerts[0].deal.cost_dkk - 320.0).abs() < 0.01);
    }

    #[test]
    fn skips_fair_price_graded_and_unknown_cards() {
        let conn = db_with_charizard();
        let items = [
            item("Charizard 4/165 Holo Rare NM", "600.00"), // only 8% below
            item("Charizard 4/165 PSA 10", "300.00"),       // graded
            item("Blastoise 2/102 Base Set Holo", "300.00"), // not in db
            item("Charizard Holo Rare NM", "300.00"),       // no number
        ];
        assert!(find_deals(&conn, &rules(), &items).unwrap().is_empty());
    }

    #[test]
    fn never_alerts_twice() {
        let conn = db_with_charizard();
        let items = [item("Charizard 4/165 Holo Rare NM", "300.00")];
        let first = find_deals(&conn, &rules(), &items).unwrap();
        db::mark_alerted(&conn, &first[0].item.item_id).unwrap();
        assert!(find_deals(&conn, &rules(), &items).unwrap().is_empty());
    }
}
