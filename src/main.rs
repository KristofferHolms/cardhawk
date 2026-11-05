mod cardmarket;
mod config;
mod db;
mod deal;
mod ebay;
mod email;
mod matcher;
mod money;
mod sealed;
mod tcgdex;

use std::error::Error;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use config::Config;

/// Cardmarket publishes once a day; refresh a bit sooner so a late file isn't missed.
const REFRESH_AFTER_SECS: u64 = 20 * 3600;
/// While a run keeps failing, email about it at most this often.
const ERROR_EMAIL_COOLDOWN_SECS: u64 = 12 * 3600;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".into());
    // Without a config there is no email address to report to.
    let config = match config::load(&config_path) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("cardhawk: {e}");
            return ExitCode::FAILURE;
        }
    };

    match run(&config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cardhawk: {e}");
            if let Err(mail_error) = report_error(&config, &*e).await {
                eprintln!("cardhawk: could not send error email: {mail_error}");
            }
            ExitCode::FAILURE
        }
    }
}

/// Emails the error unless one was sent within the cooldown. A database that
/// can't be read doesn't block the email: better a duplicate than silence.
async fn report_error(config: &Config, error: &dyn Error) -> Result<(), Box<dyn Error>> {
    let now = unix_now()?;
    let conn = db::open(&config.db_path).ok();
    let last = conn
        .as_ref()
        .and_then(|c| db::get_state(c, "error_emailed").ok().flatten())
        .and_then(|s| s.parse().ok());
    if !cooldown_over(now, last) {
        return Ok(());
    }
    let body = format!(
        "cardhawk failed and will try again next run.\n\n{error}\n\nDetails:\n{error:?}\n\n\
         While it keeps failing you get at most one email per {} hours.",
        ERROR_EMAIL_COOLDOWN_SECS / 3600
    );
    email::send(&config.email, "cardhawk: run failed", body).await?;
    if let Some(conn) = conn {
        db::set_state(&conn, "error_emailed", &now.to_string())?;
    }
    Ok(())
}

/// `last` is when the previous error email went out (Unix seconds), if any.
fn cooldown_over(now: u64, last: Option<u64>) -> bool {
    last.is_none_or(|last| now.saturating_sub(last) >= ERROR_EMAIL_COOLDOWN_SECS)
}

fn unix_now() -> Result<u64, Box<dyn Error>> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

/// One full run: refresh reference data if stale, fetch new listings, email deals.
async fn run(config: &Config) -> Result<(), Box<dyn Error>> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("cardhawk/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .build()?;
    let mut conn = db::open(&config.db_path)?;

    // Reference data: at most once a day.
    let now = unix_now()?;
    let refreshed: u64 = db::get_state(&conn, "reference_refreshed")?
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if now.saturating_sub(refreshed) > REFRESH_AFTER_SECS {
        let (guide, products, sealed) = tokio::try_join!(
            cardmarket::fetch_price_guide(&client, cardmarket::POKEMON),
            cardmarket::fetch_products(&client, cardmarket::POKEMON),
            cardmarket::fetch_sealed(&client, cardmarket::POKEMON)
        )?;
        db::replace_cardmarket(&mut conn, &guide, &products)?;
        db::replace_sealed(&mut conn, &sealed)?;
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
    let items = ebay::new_listings(
        &client,
        &token,
        ebay::POKEMON_SINGLES,
        ebay::SINGLES_FILTER,
        since.as_deref(),
    )
    .await?;

    let (candidates, mut funnel) = deal::find_deals(&conn, &config.money, &items)?;
    // Only cards that look like deals at Near Mint cost a TCGdex and a condition lookup.
    let mut alerts = Vec::with_capacity(candidates.len());
    for alert in candidates {
        match tcgdex::attacks(&client, &alert.card.card_id).await {
            Ok(attacks) if matcher::attacks_match(&attacks, &alert.card.cm_name) => {}
            Ok(_) => {
                funnel.wrong_product += 1;
                continue;
            }
            Err(e) => {
                eprintln!("cardhawk: attacks of {}: {e}", alert.card.card_id);
                continue;
            }
        }
        if alert.grade.is_some() {
            alerts.push(alert); // a slab's grade is its condition
            continue;
        }
        // A failed lookup (e.g. the listing just sold) skips only this listing.
        let condition = ebay::condition(&client, &token, &alert.item.item_id)
            .await
            .unwrap_or_else(|e| {
                eprintln!("cardhawk: condition of {}: {e}", alert.item.item_id);
                None
            });
        alerts.extend(deal::with_condition(
            &config.money,
            alert,
            condition,
            &mut funnel,
        ));
    }

    // Sealed: one search per category, each with its own cut-off.
    let mut sealed_items = Vec::new();
    let mut sealed_since = Vec::new();
    if config.money.sealed {
        for category in ebay::SEALED_CATEGORIES {
            let key = format!("ebay_since_{category}");
            let since = db::get_state(&conn, &key)?;
            let found = ebay::new_listings(
                &client,
                &token,
                category,
                ebay::SEALED_FILTER,
                since.as_deref(),
            )
            .await?;
            if let Some(newest) = found.first() {
                sealed_since.push((key, newest.item_creation_date.clone()));
            }
            sealed_items.extend(found);
        }
    }
    let catalog = sealed::Catalog::new(if config.money.sealed {
        db::sealed_products(&conn)?
    } else {
        Vec::new()
    });
    let (sealed_alerts, sealed_funnel) =
        deal::find_sealed_deals(&conn, &config.money, &catalog, &sealed_items)?;
    let sealed_deals = sealed_alerts.len();
    alerts.extend(sealed_alerts);

    if !alerts.is_empty() {
        let body = email::deals_body(&alerts);
        print!("{body}");
        email::send(&config.email, &email::deals_subject(&alerts), body).await?;
        // Only after the email went out: a failed send retries next run.
        for a in &alerts {
            db::mark_alerted(&conn, &a.item.item_id)?;
        }
    }

    if let Some(newest) = items.first() {
        db::set_state(&conn, "ebay_since", &newest.item_creation_date)?;
    }
    for (key, newest) in &sealed_since {
        db::set_state(&conn, key, newest)?;
    }
    println!(
        "{} new listings, {} deals ({funnel})",
        items.len(),
        alerts.len() - sealed_deals
    );
    if config.money.sealed {
        println!(
            "sealed: {} new listings, {sealed_deals} deals ({sealed_funnel})",
            sealed_items.len()
        );
    }

    // Working again: the next failure is reported right away.
    db::set_state(&conn, "error_emailed", "0")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_email_cooldown() {
        let hour = 3600;
        assert!(cooldown_over(100 * hour, None)); // never sent
        assert!(cooldown_over(100 * hour, Some(0))); // reset after a good run
        assert!(!cooldown_over(100 * hour, Some(99 * hour))); // sent an hour ago
        assert!(!cooldown_over(100 * hour, Some(89 * hour))); // 11 hours ago
        assert!(cooldown_over(100 * hour, Some(88 * hour))); // 12 hours ago
    }
}
