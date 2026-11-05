use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

use crate::cardmarket::{PriceGuideFile, ProductFile, SealedFile};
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
            CREATE TABLE IF NOT EXISTS cm_sealed (
                id_product      INTEGER PRIMARY KEY,
                name            TEXT NOT NULL,
                category        TEXT NOT NULL,
                id_expansion    INTEGER NOT NULL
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
            );
            CREATE INDEX IF NOT EXISTS tcgdex_cards_product ON tcgdex_cards (id_product);
            CREATE TABLE IF NOT EXISTS alerted (
                item_id         TEXT PRIMARY KEY
            );
            CREATE TABLE IF NOT EXISTS state (
                key             TEXT PRIMARY KEY,
                value           TEXT NOT NULL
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

pub fn replace_sealed(conn: &mut Connection, sealed: &SealedFile) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM cm_sealed", [])?;
    {
        let mut stmt =
            tx.prepare(            "INSERT INTO cm_sealed (id_product, name, category, id_expansion) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for p in &sealed.products {
            stmt.execute(params![
                p.id_product,
                p.name,
                p.category_name,
                p.id_expansion
            ])?;
        }
    }
    tx.commit()
}

#[derive(Debug, Clone)]
pub struct Sealed {
    pub id_product: u32,
    pub name: String,
    pub category: String,
    pub trend: Option<f64>,
    pub avg: Option<f64>,
    pub english_set: bool,
}

pub fn sealed_products(conn: &Connection) -> rusqlite::Result<Vec<Sealed>> {
    let mut stmt = conn.prepare(
        "SELECT s.id_product, s.name, s.category, p.trend, p.avg,
        EXISTS (SELECT 1 FROM cm_sealed e WHERE e.id_expansion = s.id_expansion
            AND (e.category = 'Pokémon Elite Trainer Boxes'
                 OR e.name LIKE '%Booster Bundle%' OR e.name LIKE '%Build & Battle%'))
     FROM cm_sealed s LEFT JOIN cm_prices p USING (id_product)",
    )?;
    stmt.query_map([], |r| {
        Ok(Sealed {
            id_product: r.get(0)?,
            name: r.get(1)?,
            category: r.get(2)?,
            trend: r.get(3)?,
            avg: r.get(4)?,
            english_set: r.get(5)?,
        })
    })?
    .collect()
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
    pub cm_name: String,
}

/// Cards whose set has `total` official cards and whose number equals `number`,
/// ignoring case and leading zeros
pub fn cards_by_number(
    conn: &Connection,
    number: &str,
    total: u32,
) -> rusqlite::Result<Vec<Candidate>> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.card_id, c.name, s.name, c.id_product, p.name
        FROM tcgdex_cards c
        JOIN tcgdex_sets s ON s.id = c.set_id
        JOIN cm_products p ON p.id_product = c.id_product
        WHERE s.official_count = ?2
        AND ltrim(upper(c.local_id), '0') = ltrim(upper(?1), '0')
        -- A product mapped to several cards can't tell us which card it prices.
        AND (SELECT COUNT(DISTINCT x.card_id) FROM tcgdex_cards x
             WHERE x.id_product = c.id_product) = 1
             AND NOT EXISTS (SELECT 1 FROM tcgdex_cards t
             JOIN cm_products tp ON tp.id_product = t.id_product
             WHERE t.set_id = c.set_id AND t.card_id <> c.card_id AND tp.name = p.name
             AND (upper(c.local_id) GLOB 'H[0-9]*' OR upper(t.local_id) GLOB 'H[0-9]*'))",
    )?;
    stmt.query_map(params![number, total], |r| {
        Ok(Candidate {
            card_id: r.get(0)?,
            name: r.get(1)?,
            set_name: r.get(2)?,
            id_product: r.get(3)?,
            cm_name: r.get(4)?,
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

pub fn was_alerted(conn: &Connection, item_id: &str) -> rusqlite::Result<bool> {
    conn.prepare_cached("SELECT 1 FROM alerted WHERE item_id = ?1")?
        .exists([item_id])
}

pub fn mark_alerted(conn: &Connection, item_id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO alerted (item_id) VALUES (?1)",
        [item_id],
    )?;
    Ok(())
}

pub fn get_state(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM state WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .optional()
}

pub fn set_state(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO state (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [key, value],)?;
    Ok(())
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

        let guide: PriceGuideFile =
            serde_json::from_str(r#"{"createdAt": "x", "priceGuides": []}"#).unwrap();
        let products: ProductFile = serde_json::from_str(
        r#"{"createdAt": "x", "products": [
            {"idProduct": 273699, "name": "Charizard [Energy Burn | Fire Spin]", "idExpansion": 1523, "idMetacard": 1},
            {"idProduct": 660224, "name": "Charizard [Energy Burn | Fire Spin]", "idExpansion": 1523, "idMetacard": 1}
        ]}"#,
    )
    .unwrap();
        replace_cardmarket(&mut conn, &guide, &products).unwrap();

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
    fn skips_cards_with_a_holo_twin() {
        // Real: Aquapolis Blissey 6 and H6, products 275062 and 275078.
        let set: Set = serde_json::from_str(
            r#"{"id": "ecard2", "name": "Aquapolis", "serie": {"id": "ecard"},
                "cardCount": {"official": 147}, "cards": []}"#,
        )
        .unwrap();
        let card = |id: &str, local: &str, product: u32| -> Card {
            serde_json::from_value(serde_json::json!({
                "id": id, "localId": local, "name": "Blissey",
                "thirdParty": {"cardmarket": product}
            }))
            .unwrap()
        };
        let cards = [
            card("ecard2-6", "6", 275062),
            card("ecard2-H06", "H06", 275078),
        ];
        let mut conn = open(":memory:").unwrap();
        insert_tcgdex_set(&mut conn, &set, &cards).unwrap();

        let guide: PriceGuideFile =
            serde_json::from_str(r#"{"createdAt": "x", "priceGuides": []}"#).unwrap();
        let products: ProductFile = serde_json::from_str(
            r#"{"createdAt": "x", "products": [
                {"idProduct": 275062, "name": "Blissey [Happy Healing | Smash Bomber]", "idExpansion": 1, "idMetacard": 1},
                {"idProduct": 275078, "name": "Blissey [Happy Healing | Smash Bomber]", "idExpansion": 1, "idMetacard": 1}
            ]}"#,
        )
        .unwrap();
        replace_cardmarket(&mut conn, &guide, &products).unwrap();
        assert!(cards_by_number(&conn, "6", 147).unwrap().is_empty());

        // Different Cardmarket names: not twins, so the card is found.
        conn.execute(
            "UPDATE cm_products SET name = 'Blissey [Other]' WHERE id_product = 275078",
            [],
        )
        .unwrap();
        assert_eq!(cards_by_number(&conn, "6", 147).unwrap().len(), 1);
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
    #[test]
    fn stores_sealed_products_with_prices() {
        let sealed: SealedFile = serde_json::from_str(include_str!(
            "../tests/fixtures/products_nonsingles_sample.json"
        ))
        .unwrap();
        let guide: PriceGuideFile = serde_json::from_str(
            r#"{"createdAt": "x", "priceGuides": [
                {"idProduct": 903955, "trend": 90.35, "avg": 95.37}
            ]}"#,
        )
        .unwrap();
        let products: ProductFile =
            serde_json::from_str(r#"{"createdAt": "x", "products": []}"#).unwrap();
        let mut conn = open(":memory:").unwrap();
        replace_cardmarket(&mut conn, &guide, &products).unwrap();
        replace_sealed(&mut conn, &sealed).unwrap();
        replace_sealed(&mut conn, &sealed).unwrap(); // daily refresh replaces, not duplicates

        let all = sealed_products(&conn).unwrap();
        assert_eq!(all.len(), 6);
        let etb = all.iter().find(|s| s.id_product == 903955).unwrap();
        assert_eq!(etb.name, "Delta Reign Elite Trainer Box");
        assert_eq!(etb.category, "Pokémon Elite Trainer Boxes");
        assert_eq!((etb.trend, etb.avg), (Some(90.35), Some(95.37)));
        // Not in the price guide: no prices.
        let unpriced = all.iter().find(|s| s.id_product != 903955).unwrap();
        assert_eq!((unpriced.trend, unpriced.avg), (None, None));
        assert!(etb.english_set);
        let chinese = all.iter().find(|s| s.id_product == 918518).unwrap();
        assert!(!chinese.english_set);
    }
    #[test]
    fn remembers_alerts_and_state() {
        let conn = open(":memory:").unwrap();
        assert!(!was_alerted(&conn, "v1|1|0").unwrap());
        mark_alerted(&conn, "v1|1|0").unwrap();
        mark_alerted(&conn, "v1|1|0").unwrap(); // no error on repeat
        assert!(was_alerted(&conn, "v1|1|0").unwrap());

        assert_eq!(get_state(&conn, "k").unwrap(), None);
        set_state(&conn, "k", "a").unwrap();
        set_state(&conn, "k", "b").unwrap();
        assert_eq!(get_state(&conn, "k").unwrap().as_deref(), Some("b"));
    }
}
