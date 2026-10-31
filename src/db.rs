use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

use crate::cardmarket::{PriceGuideFile, ProductFile};
use crate::tcgdex::{Card, Set};

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS cm_products (
                id_product      INTEGER PRIMARY KEY,
                name            TEXT NOT NULL,
                id_expansion    INTEGER NOT NULL,
                id_metacard     INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS cm_prices (
                id_product      INTEGER PRIMARY KEY,
                avg             REAL,
                low             REAL,
                trend           REAL,
                avg7            REAL,
                avg30           REAL,
                trend_holo      REAL
            );
            CREATE TABLE IF NOT EXISTS tcgdex_sets (
                id              TEXT PRIMARY KEY,
                name            TEXT NOT NULL,
                abbrev          TEXT,
                official_count  INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tcgdex_cards (
                card_id         TEXT NOT NULL,
                set_id          TEXT NOT NULL,
                local_id        TEXT NOT NULL,
                name            TEXT NOT NULL,
                id_product      INTEGER NOT NULL,
                PRIMARY KEY     (card_id, id_product)
            )
    ",
    )?;
    Ok(conn)
}

pub fn replace_cardmarket(
    conn: &mut Connection,
    guide: &PriceGuideFile,
    products: &ProductFile,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM cm_products", [])?;
    tx.execute("DELETE FROM cm_prices", [])?;
    {
        let mut stmt = tx.prepare(
        "INSERT INTO cm_products (id_product, name, id_expansion, id_metacard) VALUES (?1, ?2, ?3, ?4)",
      )?;
        for p in &products.products {
            stmt.execute(params![p.id_product, p.name, p.id_expansion, p.id_metacard])?;
        }
        let mut stmt = tx.prepare(
          "INSERT INTO cm_prices (id_product, avg, low, trend, avg7, avg30, trend_holo) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
        )?;
        for g in &guide.price_guides {
            stmt.execute(params![
                g.id_product,
                g.avg,
                g.low,
                g.trend,
                g.avg7,
                g.avg30,
                g.trend_holo
            ])?;
        }
    }
    tx.commit()
}

pub fn tcgdex_set_ids(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT id FROM tcgdex_sets")?;
    stmt.query_map([], |r| r.get(0))?.collect()
}

pub fn insert_tcgdex_set(conn: &mut Connection, set: &Set, cards: &[Card]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM tcgdex_cards WHERE set_id = ?1", [&set.id])?;
    tx.execute(
        "INSERT OR REPLACE INTO tcgdex_sets (id, name, abbrev, official_count)
         VALUES (?1, ?2, ?3, ?4)",
        params![set.id, set.name, set.abbrev(), set.card_count.official],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO tcgdex_cards (card_id, set_id, local_id, name, id_product)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for card in cards {
            for id_product in card.cardmarket_ids() {
                stmt.execute(params![
                    card.id,
                    set.id,
                    card.local_id,
                    card.name,
                    id_product
                ])?;
            }
        }
    }
    tx.commit()
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub card_id: String,
    pub name: String,
    pub set_name: String,
    pub id_product: u32,
}

/// Cards whose set has `total` official cards and whose number equals `number`,
/// ignoring case and leading zeros
pub fn cards_by_number(
    conn: &Connection,
    number: &str,
    total: u32,
) -> rusqlite::Result<Vec<Candidate>> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.card_id, c.name, s.name, c.id_product
        FROM tcgdex_cards c JOIN tcgdex_sets s ON s.id = c.set_id
        WHERE s.official_count = ?2
        AND ltrim(upper(c.local_id), '0') = ltrim(upper(?1), '0')",
    )?;
    stmt.query_map(params![number, total], |r| {
        Ok(Candidate {
            card_id: r.get(0)?,
            name: r.get(1)?,
            set_name: r.get(2)?,
            id_product: r.get(3)?,
        })
    })?
    .collect()
}

pub fn trend_and_avg30(
    conn: &Connection,
    ids: impl IntoIterator<Item = u32>,
) -> rusqlite::Result<Vec<(Option<f64>, Option<f64>)>> {
    let mut stmt =
        conn.prepare_cached("SELECT trend, avg30 FROM cm_prices WHERE id_product = ?1")?;
    let mut out = Vec::new();
    for id in ids {
        if let Some(row) = stmt
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
        {
            out.push(row);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn replace_is_idempotent() {
        let guide: PriceGuideFile =
            serde_json::from_str(include_str!("../tests/fixtures/price_guide_sample.json"))
                .unwrap();
        let products: ProductFile =
            serde_json::from_str(include_str!("../tests/fixtures/products_sample.json")).unwrap();
        let mut conn = open(":memory:").unwrap();

        replace_cardmarket(&mut conn, &guide, &products).unwrap();
        replace_cardmarket(&mut conn, &guide, &products).unwrap();

        assert_eq!(count(&conn, "cm_prices"), 3);
        assert_eq!(count(&conn, "cm_products"), 2);
        let trend: Option<f64> = conn
            .query_row(
                "SELECT trend FROM cm_prices WHERE id_product = 271439",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(trend, Some(270.03));
    }
    #[test]
    fn tcgdex_set_insert_is_idempotent() {
        let set: Set =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_set_sv03.5.json")).unwrap();
        let cards: Vec<Card> = vec![
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_base1-4.json"))
                .unwrap(),
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_np-1.json")).unwrap(),
        ];
        let mut conn = open(":memory:").unwrap();

        insert_tcgdex_set(&mut conn, &set, &cards).unwrap();
        insert_tcgdex_set(&mut conn, &set, &cards).unwrap();

        // Charizard has two Cardmarket ids; Kyogre ex has none.
        assert_eq!(count(&conn, "tcgdex_cards"), 2);
        assert_eq!(
            tcgdex_set_ids(&conn).unwrap(),
            HashSet::from(["sv03.5".to_string()])
        );
        let abbrev: Option<String> = conn
            .query_row("SELECT abbrev FROM tcgdex_sets", [], |r| r.get(0))
            .unwrap();
        assert_eq!(abbrev.as_deref(), Some("MEW"));
    }
    #[test]
    fn finds_cards_by_number_ignoring_zeros_and_case() {
        let set: Set =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_set_sv03.5.json")).unwrap();
        let cards: Vec<Card> = vec![
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_base1-4.json"))
                .unwrap(),
        ];
        let mut conn = open(":memory:").unwrap();
        insert_tcgdex_set(&mut conn, &set, &cards).unwrap();

        // Charizard (local id "4") stored under a set with 165 official cards.
        let found = cards_by_number(&conn, "004", 165).unwrap();
        assert_eq!(found.len(), 2); // two Cardmarket products
        assert!(
            found
                .iter()
                .all(|c| c.name == "Charizard" && c.set_name == "151")
        );
        assert!(cards_by_number(&conn, "4", 102).unwrap().is_empty());
        assert!(cards_by_number(&conn, "40", 165).unwrap().is_empty());
    }
    #[test]
    fn looks_up_prices_and_skips_unknown_products() {
        let guide: PriceGuideFile =
            serde_json::from_str(include_str!("../tests/fixtures/price_guide_sample.json"))
                .unwrap();
        let products: ProductFile =
            serde_json::from_str(include_str!("../tests/fixtures/products_sample.json")).unwrap();
        let mut conn = open(":memory:").unwrap();
        replace_cardmarket(&mut conn, &guide, &products).unwrap();

        let prices = trend_and_avg30(&conn, [271439, 999]).unwrap();
        assert_eq!(prices, [(Some(270.03), None)]);
    }
}
