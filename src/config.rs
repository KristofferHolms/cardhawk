use serde::Deserialize;

use crate::ebay::EbayConfig;
use crate::email::EmailConfig;
use crate::money::Money;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub db_path: String,
    pub email: EmailConfig,
    pub ebay: EbayConfig,
    pub money: Money,
}

pub fn load(path: &str) -> Result<Config, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("reading {path}: {e}"))?;
    Ok(toml::from_str(&text).map_err(|e| format!("parsing {path}: {e}"))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_parses() {
        let config: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        assert_eq!(config.db_path, "cardhawk.db");
        assert_eq!(config.money.to_dkk(1.0, "EUR"), Some(7.46));
    }
}
