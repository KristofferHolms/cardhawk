use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceGuideFile {
    pub created_at: String,
    pub price_guides: Vec<PriceGuide>,
}

/// Prices are in EUR. Any field may be null.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceGuide {
    pub id_product: u32,
    pub avg: Option<f64>,
    pub low: Option<f64>,
    pub trend: Option<f64>,
    pub avg7: Option<f64>,
    pub avg30: Option<f64>,
    #[serde(rename = "trend-holo")]
    pub trend_holo: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductFile {
    pub products: Vec<Product>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id_product: u32,
    pub name: String,
    pub id_expansion: u32,
    pub id_metacard: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealedProduct {
    pub id_product: u32,
    pub name: String,
    pub category_name: String,
    pub id_expansion: u32,
}

#[derive(Debug, Deserialize)]
pub struct SealedFile {
    pub products: Vec<SealedProduct>,
}

const BASE_URL: &str = "https://downloads.s3.cardmarket.com/productCatalog";

pub const POKEMON: u32 = 6;

pub async fn fetch_price_guide(
    client: &reqwest::Client,
    game: u32,
) -> reqwest::Result<PriceGuideFile> {
    client
        .get(format!("{BASE_URL}/priceGuide/price_guide_{game}.json"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

pub async fn fetch_products(client: &reqwest::Client, game: u32) -> reqwest::Result<ProductFile> {
    client
        .get(format!(
            "{BASE_URL}/productList/products_singles_{game}.json"
        ))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

pub async fn fetch_sealed(client: &reqwest::Client, game: u32) -> reqwest::Result<SealedFile> {
    client
        .get(format!(
            "{BASE_URL}/productList/products_nonsingles_{game}.json"
        ))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_price_guide() {
        let f: PriceGuideFile =
            serde_json::from_str(include_str!("../tests/fixtures/price_guide_sample.json"))
                .unwrap();
        assert_eq!(f.price_guides[0].id_product, 271439);
        assert_eq!(f.price_guides[0].trend, Some(270.03));
        assert_eq!(f.price_guides[0].avg7, None);
    }
    #[test]
    fn parses_product() {
        let f: ProductFile =
            serde_json::from_str(include_str!("../tests/fixtures/products_sample.json")).unwrap();
        assert_eq!(f.products.len(), 2);
        assert_eq!(f.products[1].id_product, 918985);
        assert_eq!(
            f.products[1].name,
            "Mega Rayquaza ex [Roar of the Ruler | Storm Emeralda]"
        );
        assert_eq!(f.products[1].id_expansion, 6704);
    }
    #[test]
    fn parses_sealed_products() {
        let f: SealedFile = serde_json::from_str(include_str!(
            "../tests/fixtures/products_nonsingles_sample.json"
        ))
        .unwrap();
        assert_eq!(f.products.len(), 6);
        assert_eq!(f.products[0].id_product, 903955);
        assert_eq!(f.products[0].name, "Delta Reign Elite Trainer Box");
        assert_eq!(f.products[0].category_name, "Pokémon Elite Trainer Boxes");
    }
}
