use std::time::Duration;

use rusqlite::Connection;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::db;

const BASE_URL: &str = "https://api.tcgdex.net/v2/en";
const REQUEST_DELAY: Duration = Duration::from_millis(200);
const RETRIES: u32 = 3;

#[derive(Debug, Deserialize)]
pub struct SetBrief {
    pub id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Set {
    pub id: String,
    pub name: String,
    pub serie: Serie,
    pub abbreviation: Option<Abbreviation>,
    pub card_count: CardCount,
    pub cards: Vec<CardBrief>,
}

#[derive(Debug, Deserialize)]
pub struct Serie {
    pub id: String,
}

#[derive(Debug, Deserialize)]
pub struct Abbreviation {
    pub official: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CardCount {
    pub official: u32,
}

#[derive(Debug, Deserialize)]
pub struct CardBrief {
    pub id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub local_id: String,
    pub name: String,
    #[serde(rename = "variants_detailed", default)]
    pub variants_detailed: Vec<Variant>,
    pub third_party: Option<ThirdParty>,
    #[serde(default)]
    pub attacks: Vec<Attack>,
}

#[derive(Debug, Deserialize)]
pub struct Attack {
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub third_party: Option<ThirdParty>,
}

#[derive(Debug, Deserialize)]
pub struct ThirdParty {
    pub cardmarket: Option<u32>,
}

impl Set {
    pub fn is_digital(&self) -> bool {
        self.serie.id == "tcgp"
    }

    pub fn abbrev(&self) -> Option<&str> {
        self.abbreviation.as_ref()?.official.as_deref()
    }
}

impl Card {
    pub fn cardmarket_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .variants_detailed
            .iter()
            .filter_map(|v| v.third_party.as_ref())
            .chain(&self.third_party)
            .filter_map(|tp| tp.cardmarket)
            .collect();

        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

pub async fn attacks(client: &reqwest::Client, card_id: &str) -> reqwest::Result<Vec<String>> {
    let card: Card = get(client, &format!("cards/{card_id}")).await?;
    Ok(card.attacks.into_iter().map(|a| a.name).collect())
}

async fn get<T: DeserializeOwned>(client: &reqwest::Client, path: &str) -> reqwest::Result<T> {
    let url = format!("{BASE_URL}/{path}");
    let mut attempt = 0;
    loop {
        tokio::time::sleep(REQUEST_DELAY).await;
        let result = async {
            client
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await
        }
        .await;
        match result {
            Err(e) if attempt < RETRIES && is_transient(&e) => {
                attempt += 1;
                eprintln!("tcgdex {path}: {e}; retry {attempt}/{RETRIES}");
                tokio::time::sleep(Duration::from_secs(5 * u64::from(attempt))).await;
            }
            other => return other,
        }
    }
}

/// Server hiccups and throttling are worth retrying; 404s and bad JSON are not.
fn is_transient(e: &reqwest::Error) -> bool {
    e.is_timeout()
        || e.is_connect()
        || e.status()
            .is_some_and(|s| s.is_server_error() || s == reqwest::StatusCode::TOO_MANY_REQUESTS)
}

pub async fn import_new_sets(
    client: &reqwest::Client,
    conn: &mut Connection,
) -> Result<(), Box<dyn std::error::Error>> {
    let done = db::tcgdex_set_ids(conn)?;
    let sets: Vec<SetBrief> = get(client, "sets").await?;

    for brief in sets.iter().filter(|s| !done.contains(&s.id)) {
        let set: Set = get(client, &format!("sets/{}", brief.id)).await?;
        let mut cards = Vec::new();
        if !set.is_digital() {
            for c in &set.cards {
                match get::<Card>(client, &format!("cards/{}", c.id)).await {
                    Ok(card) => cards.push(card),
                    // TCGdex lists a few cards its own API can't serve (e.g. "exu-%3F").
                    Err(e) if e.status() == Some(reqwest::StatusCode::NOT_FOUND) => {
                        eprintln!("tcgdex {}: not found, skipped", c.id);
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
        db::insert_tcgdex_set(conn, &set, &cards)?;

        let mapped = cards
            .iter()
            .filter(|c| !c.cardmarket_ids().is_empty())
            .count();
        println!(
            "tcgdex {} ({}): {mapped}/{} cards mapped",
            set.id,
            set.name,
            cards.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_set() {
        let set: Set =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_set_sv03.5.json")).unwrap();
        assert_eq!(set.name, "151");
        assert_eq!(set.serie.id, "sv");
        assert_eq!(set.abbrev(), Some("MEW"));
        assert_eq!(set.card_count.official, 165);
        assert_eq!(set.cards.len(), 207);
        assert_eq!(set.cards[0].id, "sv03.5-001");
        assert!(!set.is_digital());
    }

    #[test]
    fn card_with_several_printings_has_distinct_ids() {
        let card: Card =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_base1-4.json"))
                .unwrap();
        assert_eq!(card.name, "Charizard");
        assert_eq!(card.local_id, "4");
        assert_eq!(card.cardmarket_ids(), vec![273699, 660224]);
    }

    #[test]
    fn card_with_card_level_id() {
        let card: Card =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_sm7-148.json"))
                .unwrap();
        assert_eq!(card.local_id, "148");
        assert_eq!(card.cardmarket_ids(), vec![361385]);
    }

    #[test]
    fn card_without_cardmarket_id() {
        let card: Card =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_np-1.json")).unwrap();
        assert_eq!(card.name, "Kyogre ex");
        assert!(card.cardmarket_ids().is_empty());
    }
    #[test]
    fn reads_attack_names() {
        let card: Card =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_sm115-9.json"))
                .unwrap();
        let names: Vec<&str> = card.attacks.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Flamethrower", "Flare Blitz GX"]);
        // The wrong link this check exists for (a Shiny Vault reprint's product).
        assert_eq!(card.cardmarket_ids(), [381243]);
    }
}
