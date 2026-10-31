mod cardmarket;
mod db;
mod matcher;
mod money;
mod tcgdex;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("cardhawk/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .build()?;

    let (guide, products) = tokio::try_join!(
        cardmarket::fetch_price_guide(&client, cardmarket::POKEMON),
        cardmarket::fetch_products(&client, cardmarket::POKEMON)
    )?;

    let mut conn = db::open("cardhawk.db")?;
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
