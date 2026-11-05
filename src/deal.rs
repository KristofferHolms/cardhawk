use rusqlite::Connection;

use crate::db::{self, Candidate};
use crate::ebay::{Condition, Item};
use crate::matcher::{self, Grade, Grading};
use crate::money::{self, Deal, Money};
use crate::sealed::{self, Catalog};

#[derive(Debug)]
pub struct Alert<'a> {
    pub item: &'a Item,
    pub card: Candidate,
    pub deal: Deal,
    pub grade: Option<Grade>,
    pub condition: Option<Condition>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Funnel {
    pub rejected: usize,
    pub non_eu: usize,
    pub no_number: usize,
    pub no_match: usize,
    pub no_price: usize,
    pub no_cost: usize,
    pub not_cheap: usize,
    pub already_alerted: usize,
    pub low_grade: usize,
    pub unknown_condition: usize,
    pub too_played: usize,
    pub wrong_product: usize,
}

impl std::fmt::Display for Funnel {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "rejected {}, non-EU {}, graded below minimum {}, no number {}, no match {}, no reliable price {}, \
                 unknown cost {}, not cheap enough {}, already alerted {}, unknown condition {}, not cheap enough for its condition {}, wrong Cardmarket product {}",
            self.rejected,
            self.non_eu,
            self.low_grade,
            self.no_number,
            self.no_match,
            self.no_price,
            self.no_cost,
            self.not_cheap,
            self.already_alerted,
            self.unknown_condition,
            self.too_played,
            self.wrong_product,
        )
    }
}

pub fn find_deals<'a>(
    conn: &Connection,
    rules: &Money,
    items: &'a [Item],
) -> rusqlite::Result<(Vec<Alert<'a>>, Funnel)> {
    let mut alerts = Vec::new();
    let mut funnel = Funnel::default();
    for item in items {
        if matcher::rejection(&item.title).is_some() {
            funnel.rejected += 1;
            continue;
        }
        if rules.eu_seller_only && !item.country().is_some_and(money::is_eu) {
            funnel.non_eu += 1;
            continue;
        }
        let grade = match matcher::grading(&item.title) {
            Grading::Raw => None,
            Grading::Graded(g) if rules.min_graded_grade.is_some_and(|min| g.value >= min) => {
                Some(g)
            }
            Grading::Graded(_) | Grading::Unknown => {
                funnel.low_grade += 1;
                continue;
            }
        };
        let Some(number) = matcher::card_number(&item.title) else {
            funnel.no_number += 1;
            continue;
        };
        let candidates = db::cards_by_number(conn, number.number, number.total)?;
        let card = matcher::pick(&item.title, &candidates);
        let Some(&first) = card.first() else {
            funnel.no_match += 1;
            continue;
        };
        let prices = db::trend_and_avg30(conn, card.iter().map(|c| c.id_product))?;
        let Some(deal) = new_deal(conn, rules, item, &prices, &mut funnel)? else {
            continue;
        };
        alerts.push(Alert {
            item,
            card: first.clone(),
            deal,
            grade,
            condition: None,
        });
    }
    Ok((alerts, funnel))
}

pub fn find_sealed_deals<'a>(
    conn: &Connection,
    rules: &Money,
    catalog: &Catalog,
    items: &'a [Item],
) -> rusqlite::Result<(Vec<Alert<'a>>, Funnel)> {
    let mut alerts = Vec::new();
    let mut funnel = Funnel::default();
    for item in items {
        if sealed::rejection(&item.title).is_some() {
            funnel.rejected += 1;
            continue;
        }
        if rules.eu_seller_only && !item.country().is_some_and(money::is_eu) {
            funnel.non_eu += 1;
            continue;
        }
        let products = catalog.pick(&item.title);
        let Some(first) = products.first() else {
            funnel.no_match += 1;
            continue;
        };
        // Sealed products have no 30-day average: trend vs. overall average instead.
        let prices: Vec<_> = products.iter().map(|p| (p.trend, p.avg)).collect();
        let Some(deal) = new_deal(conn, rules, item, &prices, &mut funnel)? else {
            continue;
        };
        alerts.push(Alert {
            item,
            card: Candidate {
                card_id: String::new(),
                name: first.name.clone(),
                set_name: first.category.clone(),
                id_product: first.id_product,
                cm_name: first.name.clone(),
            },
            deal,
            grade: None,
            condition: None,
        });
    }
    Ok((alerts, funnel))
}

fn new_deal(
    conn: &Connection,
    rules: &Money,
    item: &Item,
    prices: &[(Option<f64>, Option<f64>)],
    funnel: &mut Funnel,
) -> rusqlite::Result<Option<Deal>> {
    let Some(reference) = money::reference_eur(prices).and_then(|eur| rules.to_dkk(eur, "EUR"))
    else {
        funnel.no_price += 1;
        return Ok(None);
    };
    let Some(cost) = item.cost_dkk(rules) else {
        funnel.no_cost += 1;
        return Ok(None);
    };
    let Some(deal) = rules.deal(cost, reference) else {
        funnel.not_cheap += 1;
        return Ok(None);
    };
    if db::was_alerted(conn, &item.item_id)? {
        funnel.already_alerted += 1;
        return Ok(None);
    }
    Ok(Some(deal))
}

pub fn with_condition<'a>(
    rules: &Money,
    mut alert: Alert<'a>,
    condition: Option<Condition>,
    funnel: &mut Funnel,
) -> Option<Alert<'a>> {
    let Some(condition) = condition else {
        funnel.unknown_condition += 1;
        return None;
    };
    let reference = alert.deal.reference_dkk * rules.condition_factors.get(condition);
    let Some(deal) = rules.deal(alert.deal.cost_dkk, reference) else {
        funnel.too_played += 1;
        return None;
    };
    alert.deal = deal;
    alert.condition = Some(condition);
    Some(alert)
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
        let (alerts, _) = find_deals(&conn, &rules(), &items).unwrap();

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
            item("Charizard 4/165 PSA 7", "300.00"),        // grade too low
            item("Blastoise 2/102 Base Set Holo", "300.00"), // not in db
            item("Charizard Holo Rare NM", "300.00"),       // no number
        ];
        let (alerts, funnel) = find_deals(&conn, &rules(), &items).unwrap();
        assert!(alerts.is_empty());
        assert_eq!(
            funnel,
            Funnel {
                low_grade: 1,
                no_number: 1,
                no_match: 1,
                not_cheap: 1,
                ..Default::default()
            }
        );
    }

    #[test]
    fn never_alerts_twice() {
        let conn = db_with_charizard();
        let items = [item("Charizard 4/165 Holo Rare NM", "300.00")];
        let (first, _) = find_deals(&conn, &rules(), &items).unwrap();
        db::mark_alerted(&conn, &first[0].item.item_id).unwrap();
        let (second, funnel) = find_deals(&conn, &rules(), &items).unwrap();
        assert!(second.is_empty());
        assert_eq!(funnel.already_alerted, 1);
    }

    #[test]
    fn skips_sellers_outside_eu_when_configured() {
        let conn = db_with_charizard();
        let mut us = item("Charizard 4/165 Holo Rare NM", "300.00");
        us.item_location = Some(crate::ebay::Location {
            country: Some("US".into()),
        });
        let items = [us];

        let mut rules = rules();
        rules.eu_seller_only = true;
        let (alerts, funnel) = find_deals(&conn, &rules, &items).unwrap();
        assert!(alerts.is_empty());
        assert_eq!(funnel.non_eu, 1);

        // Allowed again, the US listing is a deal despite 25% import VAT.
        rules.eu_seller_only = false;
        assert_eq!(find_deals(&conn, &rules, &items).unwrap().0.len(), 1);
    }
    #[test]
    fn high_grade_slab_is_compared_with_raw_price() {
        let conn = db_with_charizard();
        let items = [item("Charizard 4/165 Holo PSA 10 Gem Mint", "300.00")];

        // The example config allows grade 9 and up.
        let (alerts, _) = find_deals(&conn, &rules(), &items).unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(
            alerts[0].grade,
            Some(Grade {
                grader: "PSA",
                value: 10.0
            })
        );
        assert!((alerts[0].deal.reference_dkk - 671.40).abs() < 0.01); // raw price

        // Without the setting, graded cards are skipped.
        let mut rules = rules();
        rules.min_graded_grade = None;
        let (alerts, funnel) = find_deals(&conn, &rules, &items).unwrap();
        assert!(alerts.is_empty());
        assert_eq!(funnel.low_grade, 1);
    }
    #[test]
    fn condition_lowers_the_reference() {
        let conn = db_with_charizard();
        let rules = rules();
        // Reference 671.40 DKK; cost 320 DKK.
        let items = [item("Charizard 4/165 Holo Rare", "300.00")];
        let alert = || find_deals(&conn, &rules, &items).unwrap().0.remove(0);
        let mut funnel = Funnel::default();

        let nm = with_condition(&rules, alert(), Some(Condition::NearMint), &mut funnel).unwrap();
        assert!((nm.deal.reference_dkk - 671.40).abs() < 0.01);
        assert_eq!(nm.condition, Some(Condition::NearMint));

        // Lightly played: 671.40 * 0.8 = 537.12, still 40% below.
        let lp = with_condition(&rules, alert(), Some(Condition::Excellent), &mut funnel).unwrap();
        assert!((lp.deal.reference_dkk - 537.12).abs() < 0.01);

        // Moderately played: 402.84, only 21% below. Heavily played: never.
        assert!(with_condition(&rules, alert(), Some(Condition::VeryGood), &mut funnel).is_none());
        assert!(with_condition(&rules, alert(), Some(Condition::Poor), &mut funnel).is_none());
        assert!(with_condition(&rules, alert(), None, &mut funnel).is_none());
        assert_eq!(
            funnel,
            Funnel {
                too_played: 2,
                unknown_condition: 1,
                ..Default::default()
            }
        );
    }
    #[test]
    fn finds_sealed_deals_by_product_name() {
        let conn = db::open(":memory:").unwrap();
        let catalog = Catalog::new(vec![db::Sealed {
            id_product: 903955,
            name: "Delta Reign Elite Trainer Box".into(),
            category: "Pokémon Elite Trainer Boxes".into(),
            trend: Some(90.35),
            avg: Some(95.37),
            english_set: true,
        }]);
        // Reference: €90.35 * 7.46 = 674.01 DKK.
        let items = [
            item(
                "Pokemon TCG Mega Evolution Delta Reign Etb Sealed",
                "300.00",
            ),
            item("Pokemon TCG Delta Reign ETB English Sealed", "650.00"), // fair price
            item("Pokemon Delta Reign ETB German Sealed", "100.00"),
            item("Pokemon Surging Sparks ETB Sealed", "100.00"), // not in catalog
        ];
        let (alerts, funnel) = find_sealed_deals(&conn, &rules(), &catalog, &items).unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].card.name, "Delta Reign Elite Trainer Box");
        assert!((alerts[0].deal.reference_dkk - 674.01).abs() < 0.01);
        assert!((alerts[0].deal.cost_dkk - 320.0).abs() < 0.01);
        assert_eq!(
            funnel,
            Funnel {
                rejected: 1,
                no_match: 1,
                not_cheap: 1,
                ..Default::default()
            }
        );
    }
}
