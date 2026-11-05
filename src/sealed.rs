use crate::db::Sealed;
use crate::matcher::{is_multi_quantity, normalize};

const ALIASES: &[(&str, &str)] = &[
    (" etb ", " elite trainer box "),
    (" pc ", " pokemon center "),
    (" pokemon centre ", " pokemon center "),
    (" upc ", " ultra premium collection "),
    (" spc ", " super premium collection "),
    (" booster display ", " booster box "),
    (" 30th anniversary ", " 30th celebration "),
    (" 30th celebrations ", " 30th celebration "),
    (" 30th celebration celebrations ", " 30th celebration "),
    (" scarlet violet base set ", " scarlet violet "),
    (" sword shield base set ", " sword shield "),
    (" mega evolution base set ", " mega evolution "),
];

const REJECT_WORDS: &[&str] = &[
    // not one whole, sealed product
    "case",
    "empty",
    "opened",
    "open",
    "unsealed",
    "resealed",
    "reseal",
    "repack",
    "repacked",
    "damaged",
    "dented",
    "crushed",
    "lot",
    "lots",
    "mystery",
    "random",
    "promo",
    "protector",
    "acrylic",
    "magnetic",
    "code",
    "codes",
    "digital",
    "psa",
    "cgc",
    "bgs",
    "graded",
    "holo",
    "energy",
    // not real
    "proxy",
    "custom",
    "fake",
    "replica",
    // not English
    "japanese",
    "japan",
    "jp",
    "jpn",
    "jap",
    "japanisch",
    "chinese",
    "china",
    "simplified",
    "korean",
    "kor",
    "german",
    "deutsch",
    "de",
    "italian",
    "italiano",
    "ita",
    "french",
    "francais",
    "fr",
    "spanish",
    "espanol",
    "esp",
    "portuguese",
    "thai",
    "indonesian",
];

pub fn rejection(title: &str) -> Option<&'static str> {
    let lower = title.to_lowercase();
    for word in lower.split(|c: char| !c.is_alphanumeric()) {
        if let Some(w) = REJECT_WORDS.iter().find(|w| **w == word) {
            return Some(w);
        }
        if is_multi_quantity(word) {
            return Some("quantity");
        }
    }
    None
}

pub struct Catalog(Vec<(String, Sealed)>);

impl Catalog {
    pub fn new(products: Vec<Sealed>) -> Self {
        Catalog(
            products
                .into_iter()
                .map(|p| (normalize(without_code(&p.name)), p))
                .filter(|(name, _)| name.split_whitespace().count() >= 3)
                .collect(),
        )
    }

    pub fn pick(&self, title: &str) -> Vec<&Sealed> {
        let mut title = normalize(title);
        for (from, to) in ALIASES {
            title = title.replace(from, to);
        }
        let hits: Vec<&(String, Sealed)> = self
            .0
            .iter()
            .filter(|(name, _)| title.contains(name.as_str()))
            .collect();
        let Some(longest) = hits.iter().map(|(name, _)| name).max_by_key(|n| n.len()) else {
            return Vec::new();
        };
        if hits
            .iter()
            .any(|(name, _)| !longest.contains(name.as_str()))
        {
            return Vec::new();
        }
        if has_pack_count(&title) && !longest.contains(" pack ") {
            return Vec::new();
        }
        hits.iter()
            .filter(|(name, _)| name == longest)
            .map(|(_, p)| p)
            .collect()
    }
}

fn has_pack_count(title: &str) -> bool {
    title
        .split_whitespace()
        .zip(title.split_whitespace().skip(1))
        .any(|(n, word)| word == "pack" && n.parse::<u32>().is_ok_and(|n| n > 1))
}

fn without_code(name: &str) -> &str {
    match name.rfind(" [") {
        Some(i) if name.ends_with(']') => &name[..i],
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        let names = [
            "Delta Reign Elite Trainer Box",
            "Delta Reign Pokémon Center Elite Trainer Box",
            "Delta Reign Booster Bundle",
            "Delta Reign Booster",
            "Pitch Black Elite Trainer Box",
            "Pitch Black Pokémon Center Elite Trainer Box",
            "Evolving Skies Elite Trainer Box [LUJF]",
            "Evolving Skies Elite Trainer Box [SEGV]",
            "30th Celebration Elite Trainer Box",
            "30th Celebration Booster Bundle",
            "Celebrations Elite Trainer Box",
            "Base Set Booster Box",
            "Scarlet & Violet Booster Box",
            "Reshiram Box",
        ];
        Catalog::new(
            names
                .iter()
                .enumerate()
                .map(|(i, name)| Sealed {
                    id_product: i as u32,
                    name: name.to_string(),
                    category: String::new(),
                    trend: None,
                    avg: None,
                })
                .collect(),
        )
    }

    fn picked(title: &str) -> Vec<String> {
        catalog()
            .pick(title)
            .iter()
            .map(|p| p.name.clone())
            .collect()
    }

    #[test]
    fn matches_real_titles_by_full_product_name() {
        // Real eBay titles (2026-11-05).
        let cases = [
            (
                "Pokemon TCG Mega Evolution Delta Reign Etb Sealed",
                "Delta Reign Elite Trainer Box",
            ),
            (
                "Pokémon TCG: Pitch Black Pokemon Center Elite Trainer Box - ETB (Loose Seal)",
                "Pitch Black Pokémon Center Elite Trainer Box",
            ),
            (
                "Pokemon TCG Delta Reign Booster Bundle (6 Packs) ME06 Versiegelt Englisch OVP",
                "Delta Reign Booster Bundle",
            ),
            (
                "Pokemon TCG Mega Evolution Delta Reign Booster Pack 2026 Sealed Single Pack",
                "Delta Reign Booster",
            ),
            (
                "30th Celebrations Elite Trainer Box Sealed Brand New Pokemon",
                "30th Celebration Elite Trainer Box",
            ),
            (
                "Pokemon TCG Scarlet & Violet Base Set Booster Box 36 Packs (Rip in Seal)",
                "Scarlet & Violet Booster Box",
            ),
            (
                "Pokemon 30th Anniversary Celebrations Elite Trainer Box ETB English Sealed",
                "30th Celebration Elite Trainer Box",
            ),
        ];
        for (title, expected) in cases {
            assert_eq!(picked(title), [expected], "{title}");
        }
    }

    #[test]
    fn variants_with_codes_count_as_one_product() {
        assert_eq!(
            picked("Pokemon Evolving Skies Elite Trainer Box Sealed"),
            [
                "Evolving Skies Elite Trainer Box [LUJF]",
                "Evolving Skies Elite Trainer Box [SEGV]"
            ]
        );
    }

    #[test]
    fn no_match_for_two_products_or_unknown_ones() {
        assert!(picked("Pokemon Delta Reign ETB + Delta Reign Booster Bundle").is_empty());
        // Real: not a name Cardmarket uses.
        assert!(picked("Pokemon Delta Reign 36 Booster Display NEW & SEALED").is_empty());
        // Real: only the ETB is named in full. Harmless: the price covers both
        // items, so it never looks cheap against the ETB alone.
        assert_eq!(
            picked("Pokemon Costco 30th Celebration ETB and Booster Bundle"),
            ["30th Celebration Elite Trainer Box"]
        );
        // Real: two booster packs, not a bundle.
        assert!(picked("Pokemon TCG Delta Reign Booster Bundle, 2-Pack, New Sealed").is_empty());
        // Real: a Chinese display that happens to contain the generic "Reshiram Box".
        assert!(
            picked("POKEMON Fire White Display 10 Packs 6 Cards Sealed Reshiram Box Bundle")
                .is_empty()
        );
    }

    #[test]
    fn rejects_listings_that_are_not_one_sealed_english_product() {
        // Real eBay titles (2026-11-05).
        let cases = [
            (
                "Pokemon TCG Zarude MEP 088 Pitch Black ETB Promo Holo Factory Sealed",
                "promo",
            ),
            (
                "Pokemon TCG Premium Trainer Box Set MEGA Brave Japanese Sealed New",
                "japanese",
            ),
            (
                "PARADOSSO TEMPORALE BOX ITALIAN 36 ENVELOPES NEW SEALED POKEMON SCARLET VIOLET",
                "italian",
            ),
            (
                "PSA 10 Sky Splitting Charisma Japanese Pokemon Booster Pack",
                "psa",
            ),
            (
                "Charizard Theme Deck Vivid Voltage Pokemon TCG Cards OPENED NO CHARIZARD HOLO",
                "opened",
            ),
            (
                "2x First Partner Series One Pokemon Sealed Series 1",
                "quantity",
            ),
            (
                "Pokemon Elite Trainer Box ETB Protector Plastic Case PET UV Resistant LOT 10x",
                "protector",
            ),
            ("Pokemon 151C vol.3 China Sealed", "china"),
            (
                "Pokemon 30th Celebration ETB Sealed Basic Holo Energy Card 2026 New SEALED",
                "holo",
            ),
        ];
        for (title, word) in cases {
            assert_eq!(rejection(title), Some(word), "{title}");
        }
        assert_eq!(
            rejection("Pokemon TCG Delta Reign ETB English Brand New & Sealed"),
            None
        );
    }
}
