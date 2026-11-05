use crate::ebay::Condition;
use std::collections::HashMap;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub rates_to_dkk: HashMap<String, f64>,
    pub cardmarket_fee_pct: f64,
    pub resale_shipping_dkk: f64,
    pub import_vat_pct: f64,
    pub min_discount_pct: f64,
    pub min_profit_dkk: f64,
    pub max_discount_pct: Option<f64>,
    pub eu_seller_only: bool,
    pub min_graded_grade: Option<f64>,
    pub condition_factors: ConditionFactors,
    #[serde(default)]
    pub sealed: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionFactors {
    pub near_mint: f64,
    pub excellent: f64,
    pub very_good: f64,
    pub poor: f64,
}

impl ConditionFactors {
    pub fn get(&self, condition: Condition) -> f64 {
        match condition {
            Condition::NearMint => self.near_mint,
            Condition::Excellent => self.excellent,
            Condition::VeryGood => self.very_good,
            Condition::Poor => self.poor,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Deal {
    pub cost_dkk: f64,
    pub reference_dkk: f64,
    pub discount_pct: f64,
    pub profit_dkk: f64,
}

impl Money {
    pub fn to_dkk(&self, amount: f64, currency: &str) -> Option<f64> {
        if currency == "DKK" {
            return Some(amount);
        }
        self.rates_to_dkk.get(currency).map(|rate| amount * rate)
    }

    pub fn deal(&self, cost_dkk: f64, reference_dkk: f64) -> Option<Deal> {
        let discount_pct = (1.0 - cost_dkk / reference_dkk) * 100.0;
        let resale_dkk = reference_dkk * (1.0 - self.cardmarket_fee_pct / 100.0);
        let profit_dkk = resale_dkk - self.resale_shipping_dkk - cost_dkk;

        let plausible = self.max_discount_pct.is_none_or(|max| discount_pct <= max);
        (discount_pct >= self.min_discount_pct && profit_dkk >= self.min_profit_dkk && plausible)
            .then_some(Deal {
                cost_dkk,
                reference_dkk,
                discount_pct,
                profit_dkk,
            })
    }
}

const MAX_PRICE_SPREAD: f64 = 2.0;

pub fn reference_eur(prices: &[(Option<f64>, Option<f64>)]) -> Option<f64> {
    let mut lowest: Option<f64> = None;
    for &(trend, avg30) in prices {
        let trend = trend.filter(|&p| p > 0.0)?;
        let avg30 = avg30.filter(|&p| p > 0.0)?;
        if trend > MAX_PRICE_SPREAD * avg30 || avg30 > MAX_PRICE_SPREAD * trend {
            return None;
        }
        let low = trend.min(avg30);
        lowest = Some(lowest.map_or(low, |l| l.min(low)));
    }
    lowest
}

/// EU member states (ISO 3166-1 alpha-2). Goods from anywhere else pay import VAT.
const EU: &[&str] = &[
    "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GR", "HR", "HU", "IE", "IT",
    "LT", "LU", "LV", "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK",
];

pub fn is_eu(country: &str) -> bool {
    EU.contains(&country)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money() -> Money {
        Money {
            rates_to_dkk: HashMap::from([("EUR".into(), 7.46), ("USD".into(), 6.90)]),
            cardmarket_fee_pct: 5.0,
            resale_shipping_dkk: 20.0,
            import_vat_pct: 25.0,
            min_discount_pct: 30.0,
            min_profit_dkk: 50.0,
            max_discount_pct: None,
            eu_seller_only: true,
            min_graded_grade: None,
            condition_factors: ConditionFactors {
                near_mint: 1.0,
                excellent: 0.8,
                very_good: 0.6,
                poor: 0.0,
            },
            sealed: false,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn converts_currencies() {
        let m = money();
        assert_eq!(m.to_dkk(100.0, "DKK"), Some(100.0));
        assert!(close(m.to_dkk(10.0, "USD").unwrap(), 69.0));
        assert_eq!(m.to_dkk(10.0, "GBP"), None);
    }

    #[test]
    fn underpriced_listing_is_a_deal() {
        // Charizard ex 199/165: trend €339.51; listed at $200 + $10 shipping.
        let m = money();
        let reference = m.to_dkk(339.51, "EUR").unwrap(); // 2532.74
        let cost = m.to_dkk(210.0, "USD").unwrap(); // 1449.00
        let deal = m.deal(cost, reference).unwrap();
        assert!(close(deal.discount_pct, 42.79), "{deal:?}");
        // 2532.74 * 0.95 - 20 - 1449
        assert!(close(deal.profit_dkk, 937.11), "{deal:?}");
    }

    #[test]
    fn small_discount_is_not_a_deal() {
        assert_eq!(money().deal(2000.0, 2532.74), None); // 21% below
    }

    #[test]
    fn cheap_card_with_no_real_profit_is_not_a_deal() {
        // 66% below reference, but fee and shipping eat everything.
        assert_eq!(money().deal(5.0, 14.92), None);
    }

    #[test]
    fn reference_is_lowest_known_price() {
        // Base Set Charizard: unlimited and shadowless products.
        let prices = [(Some(497.57), Some(435.41)), (Some(3843.13), Some(3500.0))];
        assert_eq!(reference_eur(&prices), Some(435.41));
    }

    #[test]
    fn reference_gives_up_on_missing_or_disagreeing_prices() {
        // Real: Mew 29/124 Fates Collide, trend €114.46 but avg30 €49.56.
        assert_eq!(reference_eur(&[(Some(114.46), Some(49.56))]), None);
        // One product without a 30-day average spoils the whole card.
        assert_eq!(
            reference_eur(&[(Some(497.57), Some(435.41)), (Some(3843.13), None)]),
            None
        );
        assert_eq!(reference_eur(&[(None, Some(0.0))]), None);
        assert_eq!(reference_eur(&[]), None);
    }
    #[test]
    fn too_good_to_be_true_is_not_a_deal() {
        let mut m = money();
        m.max_discount_pct = Some(60.0);
        // Real: Magikarp IR 46% below passes...
        assert!(m.deal(777.0, 1448.0).is_some());
        // ...a scam "booster box" 68% below and a mismatched Charizard GX 93% below don't.
        assert_eq!(m.deal(425.0, 1340.0), None);
        assert_eq!(m.deal(242.0, 3366.0), None);
    }
}
