use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct setBrief {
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
            .filter_map(|v| v.third_party.as_ref()?.cardmarket)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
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
    fn card_without_cardmarket_id() {
        let card: Card =
            serde_json::from_str(include_str!("../tests/fixtures/tcgdex_card_sm7-148.json"))
                .unwrap();
        assert_eq!(card.local_id, "148");
        assert!(card.cardmarket_ids().is_empty());
    }
}
