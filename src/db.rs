use rusqlite::{Connection, params};

use crate::cardmarket::{PriceGuideFile, ProductFile};

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS cm_products (
      id_product    INTEGER PRIMARY KEY,
      name          TEXT NOT NULL,
      id_expansion  INTEGER NOT NULL,
      id_metacard   INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS cm_prices (
      id_product  INTEGER PRIMARY KEY,
      avg         REAL,
      low         REAL,
      trend       REAL,
      avg7        REAL,
      avg30       REAL,
      trend_holo  REAL
    );",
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
}
