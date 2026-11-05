use serde::Deserialize;

use crate::money::{self, Money};

const TOKEN_URL: &str = "https://api.ebay.com/identity/v1/oauth2/token";
const SEARCH_URL: &str = "https://api.ebay.com/buy/browse/v1/item_summary/search";
const ITEM_URL: &str = "https://api.ebay.com/buy/browse/v1/item";

/// eBay category "Pokémon Individual Cards".
pub const POKEMON_SINGLES: &str = "183454";

pub const SEALED_CATEGORIES: [&str; 3] = ["261044", "183456", "183457"];
pub const SINGLES_FILTER: &str = "deliveryCountry:DK,buyingOptions:{FIXED_PRICE}";
pub const SEALED_FILTER: &str = "deliveryContry:DK,buyingOptions:{FIXED_PRICE},conditionIds:{1000}";
/// 200 listings per page; about 750 new listings arrive per hour.
const PAGE_SIZE: &str = "200";
/// Safety cap: 10 pages = 2000 listings, a few hours of new listings.
const MAX_PAGES: usize = 10;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EbayConfig {
    pub app_id: String,
    pub cert_id: String,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

/// Application token for public APIs like Browse. Valid for 2 hours, so one pr run is enough.
pub async fn token(client: &reqwest::Client, config: &EbayConfig) -> reqwest::Result<String> {
    let token: Token = client
        .post(TOKEN_URL)
        .basic_auth(&config.app_id, Some(&config.cert_id))
        .form(&[
            ("grant_type", "client_credentials"),
            ("scope", "https://api.ebay.com/oauth/api_scope"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(token.access_token)
}

pub async fn new_listings(
    client: &reqwest::Client,
    token: &str,
    category: &str,
    filter: &str,
    since: Option<&str>,
) -> reqwest::Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut request = client.get(SEARCH_URL).query(&[
        ("q", "pokemon"),
        ("category_ids", category),
        ("filter", filter),
        ("sort", "newlyListed"),
        ("limit", PAGE_SIZE),
    ]);
    for _ in 0..MAX_PAGES {
        let page: SearchPage = request
            .bearer_auth(token)
            .header("X-EBAY-C-MARKETPLACE-ID", "EBAY_US")
            .header("X-EBAY-C-ENDUSERCTX", "contextualLocation=country=DK")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        match take_newer(page, since, &mut items) {
            Some(next) => request = client.get(next),
            None => break,
        }
    }
    dedup_by_id(&mut items);
    Ok(items)
}

pub async fn condition(
    client: &reqwest::Client,
    token: &str,
    item_id: &str,
) -> reqwest::Result<Option<Condition>> {
    let detail: ItemDetail = client
        .get(format!("{ITEM_URL}/{}", item_id.replace('|', "%7C")))
        .bearer_auth(token)
        .header("X-EBAY-C-MARKETPLACE-ID", "EBAY_US")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(detail.condition())
}

fn dedup_by_id(items: &mut Vec<Item>) {
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| seen.insert(i.item_id.clone()));
}

fn take_newer(page: SearchPage, since: Option<&str>, out: &mut Vec<Item>) -> Option<String> {
    let before = out.len();
    let total = page.item_summaries.len();
    out.extend(
        page.item_summaries
            .into_iter()
            .filter(|i| since.is_none_or(|s| i.item_creation_date.as_str() >= s)),
    );
    let reached_older = out.len() - before < total;
    if reached_older { None } else { page.next }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    #[serde(default)]
    pub item_summaries: Vec<Item>,
    pub next: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub item_id: String,
    pub title: String,
    pub price: Amount,
    #[serde(default)]
    pub shipping_options: Vec<ShippingOptions>,
    pub item_web_url: String,
    pub item_location: Option<Location>,
    #[serde(default)]
    pub item_creation_date: String,
}

#[derive(Debug, Deserialize)]
pub struct Amount {
    pub value: String,
    pub currency: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingOptions {
    pub shipping_cost: Option<Amount>,
}

#[derive(Debug, Deserialize)]
pub struct Location {
    pub country: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Condition {
    NearMint,
    Excellent,
    VeryGood,
    Poor,
}

impl std::fmt::Display for Condition {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Condition::NearMint => "Near mint or better",
            Condition::Excellent => "Lightly played (Excellent)",
            Condition::VeryGood => "Moderately played (Very good)",
            Condition::Poor => "Heavily played (Poor)",
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemDetail {
    #[serde(default)]
    condition_descriptors: Vec<Descriptor>,
}

#[derive(Deserialize)]
struct Descriptor {
    name: String,
    #[serde(default)]
    values: Vec<DescriptorValue>,
}

#[derive(Deserialize)]
struct DescriptorValue {
    content: String,
}

impl ItemDetail {
    fn condition(&self) -> Option<Condition> {
        let descriptor = self
            .condition_descriptors
            .iter()
            .find(|d| d.name == "Card Condition")?;
        let text = descriptor.values.first()?.content.to_lowercase();
        [
            ("near mint", Condition::NearMint),
            ("lightly played", Condition::Excellent),
            ("moderately played", Condition::VeryGood),
            ("heavily played", Condition::Poor),
        ]
        .into_iter()
        .find(|(prefix, _)| text.starts_with(prefix))
        .map(|(_, c)| c)
    }
}

impl Amount {
    fn to_dkk(&self, money: &Money) -> Option<f64> {
        money.to_dkk(self.value.parse().ok()?, &self.currency)
    }
}

impl Item {
    pub fn cost_dkk(&self, money: &Money) -> Option<f64> {
        let shipping = self.shipping_options.first()?.shipping_cost.as_ref()?;
        let total = self.price.to_dkk(money)? + shipping.to_dkk(money)?;
        if money::is_eu(self.country()?) {
            Some(total)
        } else {
            Some(total * (1.0 + money.import_vat_pct / 100.0))
        }
    }
    pub fn country(&self) -> Option<&str> {
        self.item_location.as_ref()?.country.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> SearchPage {
        serde_json::from_str(include_str!("../tests/fixtures/ebay_search.json")).unwrap()
    }

    fn money() -> Money {
        toml::from_str::<crate::config::Config>(include_str!("../config.example.toml"))
            .unwrap()
            .money
    }

    #[test]
    fn parses_search_page() {
        let page = page();
        assert_eq!(page.item_summaries.len(), 50);
        assert!(page.next.unwrap().contains("offset=50"));

        let first = &page.item_summaries[0];
        assert_eq!(first.item_id, "v1|128166024626|0");
        assert!(first.title.starts_with("Flapple Vmax - 082/070"));
        assert_eq!(first.price.value, "74.75");
        assert_eq!(first.price.currency, "DKK");
    }

    #[test]
    fn cost_from_eu_has_no_vat() {
        // Italy: 74.75 + 14.58 shipping.
        let item = &page().item_summaries[0];
        assert!((item.cost_dkk(&money()).unwrap() - 89.33).abs() < 0.01);
    }

    #[test]
    fn cost_from_outside_eu_adds_import_vat() {
        // USA: (13.33 + 91.83 shipping) * 1.25.
        let item = &page().item_summaries[2];
        assert!(item.title.starts_with("Feebas"));
        assert!((item.cost_dkk(&money()).unwrap() - 131.45).abs() < 0.01);
    }

    #[test]
    fn cost_unknown_without_shipping_or_location() {
        let mut item = page().item_summaries.remove(0);
        item.item_location = None;
        assert_eq!(item.cost_dkk(&money()), None);
        item.shipping_options.clear();
        assert_eq!(item.cost_dkk(&money()), None);
    }
    #[test]
    fn takes_all_and_continues_without_since() {
        let mut out = Vec::new();
        let next = take_newer(page(), None, &mut out);
        assert_eq!(out.len(), 50);
        assert!(next.unwrap().contains("offset=50"));
    }

    #[test]
    fn stops_at_listings_older_than_since() {
        // Items are newest first; items 9 and 10 share this timestamp.
        let mut out = Vec::new();
        let next = take_newer(page(), Some("2026-10-31T13:35:58.000Z"), &mut out);
        assert_eq!(out.len(), 11);
        assert_eq!(next, None);
    }
    #[test]
    fn removes_items_repeated_across_pages() {
        let mut items = page().item_summaries;
        items.extend(page().item_summaries.into_iter().take(10));
        dedup_by_id(&mut items);
        assert_eq!(items.len(), 50);
        assert_eq!(items[0].item_id, "v1|128166024626|0");
    }
    #[test]
    fn reads_card_condition() {
        let detail = |json| {
            serde_json::from_str::<ItemDetail>(json)
                .unwrap()
                .condition()
        };
        assert_eq!(
            detail(include_str!("../tests/fixtures/ebay_item_near_mint.json")),
            Some(Condition::NearMint)
        );
        assert_eq!(
            detail(include_str!(
                "../tests/fixtures/ebay_item_lightly_played.json"
            )),
            Some(Condition::Excellent)
        );
        // Spelled differently by some sellers' tools.
        assert_eq!(
            detail(
                r#"{"conditionDescriptors": [{"name": "Card Condition", "values": [{"content": "Near Mint or Better"}]}]}"#
            ),
            Some(Condition::NearMint)
        );
        // Older listings and slabs have no card condition.
        assert_eq!(detail("{}"), None);
    }
}
