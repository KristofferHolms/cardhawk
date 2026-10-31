mod cardmarket;
mod config;
mod db;
mod ebay;
mod matcher;
mod money;
mod tcgdex;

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

    let token = ebay::token(&client, &config.ebay).await?;
    let items = ebay::new_listings(&client, &token, None).await?;
    println!(
        "eBay: {} listings, newest {}",
        items.len(),
        items[0].item_creation_date
    );

    let (guide, products) = tokio::try_join!(
        cardmarket::fetch_price_guide(&client, cardmarket::POKEMON),
        cardmarket::fetch_products(&client, cardmarket::POKEMON)
    )?;

    let mut conn = db::open(&config.db_path)?;
    db::replace_cardmarket(&mut conn, &guide, &products)?;
    tcgdex::import_new_sets(&client, &mut conn).await?;

    println!(
        "Price guide {}: {} entries; catalog {}: {} products",
        guide.created_at,
        guide.price_guides.len(),
        products.created_at,
        products.products.len()
    );
    Ok(())
}
