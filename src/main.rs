mod cardmarket;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("cardhawk/", env!("CARGO_PKG_VERSION")))
        .build()?;

    let (guide, products) = tokio::try_join!(
        cardmarket::fetch_price_guide(&client, cardmarket::POKEMON),
        cardmarket::fetch_products(&client, cardmarket::POKEMON)
    )?;

    println!(
        "Price guide {}: {} entries; catalog {}: {} products",
        guide.created_at,
        guide.price_guides.len(),
        products.created_at,
        products.products.len()
    );
    Ok(())
}
