// Collector number as printed on the card
#[derive(Debug, PartialEq)]
pub struct CardNumber<'a> {
    pub number: &'a str,
    pub total: u32,
}

/// Finds the first "number/total" in a listing title.
pub fn card_number(title: &str) -> Option<CardNumber<'_>> {
    for (i, _) in title.match_indices('/') {
        let left = title[..i].trim_end();
        let right = title[i + 1..].trim_start();
        let number = left.rsplit(|c: char| !c.is_ascii_alphanumeric()).next()?;
        let total = right.split(|c: char| !c.is_ascii_alphanumeric()).next()?;
        let total = total.trim_start_matches(|c: char| c.is_ascii_alphabetic());

        if number.bytes().any(|b| b.is_ascii_digit())
            && let Ok(total) = total.parse()
        {
            return Some(CardNumber { number, total });
        }
    }
    None
}

const REJECT_WORDS: &[&str] = &[
    // graded
    "graded",
    "slab",
    "slabbed",
    // more than one card, or the buyer picks one
    "lot",
    "lots",
    "bundle",
    "bulk",
    "playset",
    "choose",
    "pick",
    "random",
    "mystery",
    // not english
    "japanese",
    "japan",
    "jp",
    "jpn",
    "korean",
    "kr",
    "chinese",
    "chn",
    "german",
    "deutsch",
    "french",
    "italian",
    "spanish",
    "portuguese",
    "thai",
    "indonesian",
    // not a real card
    "proxy",
    "custom",
    "orica",
    "replica",
    "code",
];

const GRADES: &[&str] = &["psa", "bgs", "cgc", "sgc", "beckett"];

pub fn rejection(title: &str) -> Option<&'static str> {
    let lower = title.to_lowercase();
    for word in lower.split(|c: char| !c.is_alphanumeric()) {
        if let Some(w) = REJECT_WORDS.iter().find(|w| **w == word) {
            return Some(w);
        }
        if let Some(g) = GRADES.iter().find(|g| {
            word.strip_prefix(**g)
                .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
        }) {
            return Some(g);
        }
        if is_multi_quantity(word) {
            return Some("quantity");
        }
    }
    None
}

fn is_multi_quantity(word: &str) -> bool {
    word.strip_prefix('x')
        .or_else(|| word.strip_suffix('x'))
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n > 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(number: &str, total: u32) -> Option<CardNumber<'_>> {
        Some(CardNumber { number, total })
    }

    #[test]
    fn finds_card_numbers_in_titles() {
        let cases = [
            (
                "Charizard ex 199/165 Pokemon 151 Special Illustration Rare NM",
                n("199", 165),
            ),
            (
                "Pokemon TCG Charizard Base Set 4/102 Holo Rare WOTC",
                n("4", 102),
            ),
            (
                "Bulbasaur 001/165 Scarlet & Violet 151 Pokémon Card",
                n("001", 165),
            ),
            (
                "Umbreon VMAX 215/203 Evolving Skies Alt Art Pokemon",
                n("215", 203),
            ),
            (
                "Charizard TG03/TG30 Lost Origin Trainer Gallery",
                n("TG03", 30),
            ),
            ("Shiny Charizard GX SV49/SV94 Hidden Fates", n("SV49", 94)),
            ("Pikachu ex #238/191 Surging Sparks", n("238", 191)),
            ("Mewtwo (56 / 165) Pokémon 151 Holo", n("56", 165)),
            ("Gengar 94/203 Evolving Skies NM/M Holo", n("94", 203)),
        ];
        for (title, expected) in cases {
            assert_eq!(card_number(title), expected, "{title}");
        }
    }

    #[test]
    fn ignores_slashes_that_are_not_card_numbers() {
        for title in [
            "Charizard ex Pokemon 151 SIR NM/M",
            "Pikachu Holo/Reverse Holo Promo",
            "Mew ex Paldean Fates",
        ] {
            assert_eq!(card_number(title), None, "{title}");
        }
    }
    #[test]
    fn rejects_graded_lots_foreign_and_fakes() {
        let cases = [
            ("Charizard ex 199/165 Pokemon 151 PSA 10 Gem Mint", "psa"),
            ("Umbreon VMAX 215/203 BGS9.5 Evolving Skies", "bgs"),
            ("CGC 9.5 Pikachu ex 238/191", "cgc"),
            ("Pokemon card lot 50 cards holo rares", "lot"),
            ("Japanese Charizard ex 201/165 SV2a", "japanese"),
            ("Pikachu 027/185 Vivid Voltage x4 Playset", "quantity"),
            ("Choose your card Evolving Skies holo", "choose"),
            ("Custom Charizard Gold Card", "custom"),
        ];
        for (title, reason) in cases {
            assert_eq!(rejection(title), Some(reason), "{title}");
        }
    }

    #[test]
    fn keeps_raw_english_singles() {
        for title in [
            "Lotad 070/193 Paldea Evolved Reverse Holo",
            "Fan Rotom 153/195 Silver Tempest",
            "Metal Energy 019/030 Trainer Kit",
            "Prime Catcher 157/162 ACE SPEC Temporal Forces",
            "Psyduck 054/165 Pokémon 151",
            "1x Charizard ex 199/165 Pokemon 151 English NM",
        ] {
            assert_eq!(rejection(title), None, "{title}");
        }
    }
}
