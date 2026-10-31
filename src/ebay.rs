use serde::Deserialize;

use crate::money::{self, Money};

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
    pub buying_options: Vec<String>,
    pub item_creation_date: String,
    pub item_end_date: Option<String>,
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

impl Amount {
    fn to_dkk(&self, money: &Money) -> Option<f64> {
        money.to_dkk(self.value.parse().ok()?, &self.currency)
    }
}

impl Item {
    pub fn is_auction(&self) -> bool {
        self.buying_options.iter().any(|o| o == "AUCTION")
    }

    pub fn cost_dkk(&self, money: &Money) -> Option<f64> {
        let shipping = self.shipping_options.first()?.shipping_cost.as_ref()?;
        let total = self.price.to_dkk(money)? + shipping.to_dkk(money)?;
        let country = self.item_location.as_ref()?.country.as_deref()?;

        if money::is_eu(country) {
            Some(total)
        } else {
            Some(total * (1.0 + money.import_vat_pct / 100.0))
        }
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
        assert!(!first.is_auction());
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
}
