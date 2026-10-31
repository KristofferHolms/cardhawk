mod cardmarket;
mod config;
mod db;
mod deal;
mod ebay;
mod email;
mod matcher;
mod money;
mod tcgdex;

use std::time::{SystemTime, UNIX_EPOCH};

/// Cardmarket publishes once a day; refresh a bit sooner so a late file isn't missed.
const REFRESH_AFTER_SECS: u64 = 20 * 3600;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".into());
    let config = config::load(&config_path)?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("cardhawk/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .build()?;
    let mut conn = db::open(&config.db_path)?;

    // Reference data: at most once a day.
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let refreshed: u64 = db::get_state(&conn, "reference_refreshed")?
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if now.saturating_sub(refreshed) > REFRESH_AFTER_SECS {
        let (guide, products) = tokio::try_join!(
            cardmarket::fetch_price_guide(&client, cardmarket::POKEMON),
            cardmarket::fetch_products(&client, cardmarket::POKEMON)
        )?;
        db::replace_cardmarket(&mut conn, &guide, &products)?;
        tcgdex::import_new_sets(&client, &mut conn).await?;
        db::set_state(&conn, "reference_refreshed", &now.to_string())?;
        println!(
            "Reference data refreshed (price guide {})",
            guide.created_at
        );
    }

    // New listings since the newest one we saw last run.
    let token = ebay::token(&client, &config.ebay).await?;
    let since = db::get_state(&conn, "ebay_since")?;
    let items = ebay::new_listings(&client, &token, since.as_deref()).await?;

    let alerts = deal::find_deals(&conn, &config.money, &items)?;
    for a in &alerts {
        if !alerts.is_empty() {
            let body = email::deals_body(&alerts);
            print!("{body}");
            email::send(&config.email, &email::deals_subject(&alerts), body).await?;
            // Only after the email went out: a failed send retries next run.
            for a in &alerts {
                db::mark_alerted(&conn, &a.item.item_id)?;
            }
        }
    }
    if let Some(newest) = items.first() {
        db::set_state(&conn, "ebay_since", &newest.item_creation_date)?;
    }
    println!("{} new listings, {} deals", items.len(), alerts.len());
    Ok(())
}
