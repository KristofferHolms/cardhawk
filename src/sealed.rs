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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Language {
    English,
    Japanese,
    Chinese,
    Korean,
}

/// The language a title names; English when none.
fn title_language(normalized: &str) -> Language {
    for word in normalized.split_whitespace() {
        match word {
            "japanese" | "japan" | "jp" | "jpn" | "jap" | "japanisch" => return Language::Japanese,
            "chinese" | "china" | "simplified" => return Language::Chinese,
            "korean" | "korea" | "kor" => return Language::Korean,
            _ => {}
        }
    }
    Language::English
}

/// Cardmarket marks Chinese and Korean products in the name; Japanese sets have
/// their own names ("Terastal Festival ex") and no English-only products.
fn product_language(p: &Sealed) -> Language {
    let words: Vec<String> = normalize(&p.name)
        .split_whitespace()
        .map(String::from)
        .collect();
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("chinese")
        || p.name.contains("S-Ch")
        || p.name.contains("T-Ch")
        || set_code(&p.name).is_some_and(|c| c.ends_with('C'))
    {
        Language::Chinese
    } else if has("korean") {
        Language::Korean
    } else if has("jp") || has("japanese") || !p.english_set {
        // ponytail: vintage English sets (no ETBs back then) count as Japanese too;
        // max_discount_pct stops the worst mixups.
        Language::Japanese
    } else {
        Language::English
    }
}

/// Sellers of Japanese products often leave "Japanese" out; Japanese names are
/// unique, so an English title may match them. The other way round it may not.
fn compatible(title: Language, product: Language) -> bool {
    title == product || (title == Language::English && product == Language::Japanese)
}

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
    "presale",
    "preorder",
    "pre",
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

pub struct Catalog(Vec<(String, Language, Sealed)>);

impl Catalog {
    pub fn new(products: Vec<Sealed>) -> Self {
        Catalog(
            products
                .into_iter()
                .map(|p| {
                    let name = normalize(without_code(without_set_code(&p.name)));
                    (name, product_language(&p), p)
                })
                // Too generic to find in a title: "Reshiram Box", "Lucario Tin".
                .filter(|(name, _, _)| name.split_whitespace().count() >= 3)
                .collect(),
        )
    }

    pub fn pick(&self, title: &str) -> Vec<&Sealed> {
        let mut title = normalize(title);
        for (from, to) in ALIASES {
            title = title.replace(from, to);
        }
        let language = title_language(&title);
        let hits: Vec<(&String, &Sealed)> = self
            .0
            .iter()
            .filter(|(name, lang, _)| compatible(language, *lang) && title.contains(name.as_str()))
            .map(|(name, _, p)| (name, p))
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
            .map(|(_, p)| *p)
            .collect()
    }
}

fn has_pack_count(title: &str) -> bool {
    title
        .split_whitespace()
        .zip(title.split_whitespace().skip(1))
        .any(|(n, word)| word == "pack" && n.parse::<u32>().is_ok_and(|n| n > 1))
}

/// Chinese products start with a set code: "CSV10C: Chasing Glory Together Booster Box".
fn set_code(name: &str) -> Option<&str> {
    let (code, _) = name.split_once(": ")?;
    let is_code = !code.contains(' ')
        && code.bytes().any(|b| b.is_ascii_digit())
        && code.bytes().any(|b| b.is_ascii_alphabetic());
    is_code.then_some(code)
}

fn without_set_code(name: &str) -> &str {
    match set_code(name) {
        Some(code) => &name[code.len() + 2..],
        None => name,
    }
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
        // (name, english_set)
        let products = [
            ("Delta Reign Elite Trainer Box", true),
            ("Delta Reign Pokémon Center Elite Trainer Box", true),
            ("Delta Reign Booster Bundle", true),
            ("Delta Reign Booster", true),
            ("Pitch Black Elite Trainer Box", true),
            ("Pitch Black Pokémon Center Elite Trainer Box", true),
            ("Evolving Skies Elite Trainer Box [LUJF]", true),
            ("Evolving Skies Elite Trainer Box [SEGV]", true),
            ("30th Celebration Elite Trainer Box", true),
            ("30th Celebration Booster Bundle", true),
            ("Celebrations Elite Trainer Box", true),
            ("Base Set Booster Box", false),
            ("Scarlet & Violet Booster Box", true),
            ("Reshiram Box", false),
            ("Surging Sparks Booster Box", true),
            ("Mega Brave Booster Box", false),
            ("Terastal Festival ex Booster Box", false),
            ("CSV10C: Chasing Glory Together Booster Box", false),
            ("Korean Terastal Festival ex Binder Set", false),
        ];
        Catalog::new(
            products
                .iter()
                .enumerate()
                .map(|(i, &(name, english_set))| Sealed {
                    id_product: i as u32,
                    name: name.to_string(),
                    category: String::new(),
                    trend: None,
                    avg: None,
                    english_set,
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
    fn asian_titles_match_only_products_in_their_language() {
        // Japanese sets have their own names, with or without "Japanese" in the title.
        assert_eq!(
            picked("Pokemon Card Game Mega Brave Booster Box M1L Japanese Sealed"),
            ["Mega Brave Booster Box"]
        );
        assert_eq!(
            picked("Pokemon Terastal Festival ex Booster Box sv8a"),
            ["Terastal Festival ex Booster Box"]
        );
        // A Japanese box named after its English counterpart must not get the English price.
        assert!(picked("Pokemon Japanese Surging Sparks Booster Box Sealed").is_empty());
        // Chinese: found without the set code, and only by a Chinese title.
        assert_eq!(
            picked("Pokemon Simplified Chinese Chasing Glory Together Booster Box CSV10C"),
            ["CSV10C: Chasing Glory Together Booster Box"]
        );
        assert!(picked("Pokemon Chasing Glory Together Booster Box").is_empty());
        assert_eq!(
            picked("Pokemon Korean Terastal Festival ex Binder Set Sealed"),
            ["Korean Terastal Festival ex Binder Set"]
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
            (
                "Pokemon 30th Celebration ETB Sealed Basic Holo Energy Card 2026 New SEALED",
                "holo",
            ),
            (
                "** PRESALE ** 30th Anniversary Pokemon Center ETB",
                "presale",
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
