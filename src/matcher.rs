use crate::db::Candidate;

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
    "kor",
    "chinese",
    "chn",
    "german",
    "deu",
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
    // Condition too poor
    "damaged",
    "dmg",
    "creased",
    "poor",
];

const GRADERS: &[(&str, &str)] = &[
    ("psa", "PSA"),
    ("bgs", "BGS"),
    ("beckett", "BGS"),
    ("cgc", "CGC"),
    ("sgc", "SGC"),
];

const SLAB_WORDS: &[&str] = &["graded", "slab", "slabbed"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    pub grader: &'static str,
    pub value: f64,
}

#[derive(Debug, PartialEq)]
pub enum Grading {
    Raw,
    Graded(Grade),
    Unknown,
}

pub fn grading(title: &str) -> Grading {
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    let mut slab_word = false;
    for (i, word) in words.iter().enumerate() {
        for &(token, grader) in GRADERS {
            let Some(rest) = word.strip_prefix(token) else {
                continue;
            };
            let value = if rest.is_empty() {
                words[i + 1..].iter().take(3).find_map(|w| parse_grade(w))
            } else if let Some(value) = parse_grade(rest) {
                Some(value)
            } else {
                continue;
            };
            return match value {
                Some(value) => Grading::Graded(Grade { grader, value }),
                None => Grading::Unknown,
            };
        }
        slab_word |= SLAB_WORDS.contains(word);
    }
    if slab_word {
        Grading::Unknown
    } else {
        Grading::Raw
    }
}

fn parse_grade(word: &str) -> Option<f64> {
    word.parse().ok().filter(|g| (1.0..=10.0).contains(g))
}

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

pub fn is_multi_quantity(word: &str) -> bool {
    word.strip_prefix('x')
        .or_else(|| word.strip_suffix('x'))
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n > 1)
}

pub fn pick<'a>(title: &str, candidates: &'a [Candidate]) -> Vec<&'a Candidate> {
    let title = normalize(title);
    let named: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| {
            title.contains(&normalize(&c.name))
                && same_card(&c.name, &c.cm_name)
                && !is_wrong_reprint(&title, c)
        })
        .collect();
    let Some(longest) = named.iter().map(|c| c.name.len()).max() else {
        return Vec::new();
    };
    let best: Vec<&Candidate> = named
        .into_iter()
        .filter(|c| c.name.len() == longest)
        .collect();
    if best.iter().any(|c| c.card_id != best[0].card_id) {
        return Vec::new();
    }
    best
}

const HARMLESS_EXTRAS: &[&str] = &["lv", "delta", "species", "basic"];

fn same_card(tcgdex_name: &str, cardmarket_name: &str) -> bool {
    let cm = match cardmarket_name.rfind(" [") {
        Some(i) if cardmarket_name.ends_with(']') => &cardmarket_name[..i],
        _ => cardmarket_name,
    };
    let (ours, theirs) = (normalize(tcgdex_name), normalize(cm));
    let ours: Vec<&str> = ours.split_whitespace().collect();
    let theirs: Vec<&str> = theirs.split_whitespace().collect();

    ours.iter().all(|w| theirs.contains(w))
        && theirs.iter().all(|w| {
            ours.contains(w) || HARMLESS_EXTRAS.contains(w) || w.bytes().all(|b| b.is_ascii_digit())
        })
}
const REPRINT_WORDS: &[&str] = &[" celebrations ", " celebration ", " classic collection "];

fn is_wrong_reprint(title: &str, c: &Candidate) -> bool {
    REPRINT_WORDS.iter().any(|w| title.contains(w))
        && !["Celebration", "Classic Collection"]
            .iter()
            .any(|s| c.set_name.contains(s))
}

pub fn attacks_match(attacks: &[String], cardmarket_name: &str) -> bool {
    let Some(start) = cardmarket_name.rfind(" [") else {
        return true;
    };
    let listed: Vec<String> = cardmarket_name[start + 2..]
        .trim_end_matches(']')
        .split('|')
        .map(normalize)
        .collect();
    attacks.iter().all(|a| listed.contains(&normalize(a)))
}

pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push(' ');
    for c in s.chars() {
        let c = match c {
            'é' | 'É' => 'e',
            c => c.to_ascii_lowercase(),
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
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
    fn rejects_lots_foreign_and_fakes() {
        let cases = [
            ("Pokemon card lot 50 cards holo rares", "lot"),
            ("Japanese Charizard ex 201/165 SV2a", "japanese"),
            ("Pikachu 027/185 Vivid Voltage x4 Playset", "quantity"),
            ("Choose your card Evolving Skies holo", "choose"),
            ("Custom Charizard Gold Card", "custom"),
            (
                "Umbreon VMAX 215/203 Evolving Skies DAMAGED crease",
                "damaged",
            ),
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
    fn cand(card_id: &str, name: &str, id_product: u32) -> Candidate {
        Candidate {
            card_id: card_id.into(),
            name: name.into(),
            set_name: String::new(),
            id_product,
            cm_name: name.into(),
        }
    }

    fn picked(title: &str, candidates: &[Candidate]) -> Vec<u32> {
        pick(title, candidates)
            .iter()
            .map(|c| c.id_product)
            .collect()
    }

    #[test]
    fn picks_card_by_name_longest_wins() {
        // Real collision: 6/165 is Expedition Charizard and 151 Charizard ex.
        let six_of_165 = [
            cand("ecard1-6", "Charizard", 274881),
            cand("sv03.5-006", "Charizard ex", 733601),
        ];
        assert_eq!(
            picked("Charizard ex 006/165 Pokemon 151 Double Rare", &six_of_165),
            [733601]
        );
        assert_eq!(
            picked("Charizard 6/165 Expedition Holo Rare", &six_of_165),
            [274881]
        );
        // "ex" inside "Expedition" is not the word "ex".
        assert_eq!(picked("Charizard Expedition 6/165", &six_of_165), [274881]);
    }

    #[test]
    fn picks_among_sets_sharing_a_number() {
        // Real collision: TG03/TG30 exists in four Trainer Galleries.
        let tg03 = [
            cand("swsh9tg-TG03", "Octillery", 1),
            cand("swsh10tg-TG03", "Kingdra", 2),
            cand("swsh11tg-TG03", "Charizard", 3),
            cand("swsh12tg-TG03", "Flaaffy", 4),
        ];
        assert_eq!(
            picked("Charizard TG03/TG30 Lost Origin Trainer Gallery", &tg03),
            [3]
        );
    }

    #[test]
    fn returns_all_products_of_one_card() {
        let base_charizard = [
            cand("base1-4", "Charizard", 273699),
            cand("base1-4", "Charizard", 660224),
        ];
        assert_eq!(
            picked("Charizard 4/102 Base Set Holo", &base_charizard),
            [273699, 660224]
        );
    }

    #[test]
    fn no_match_when_name_missing_or_ambiguous() {
        let six_of_165 = [
            cand("ecard1-6", "Charizard", 274881),
            cand("sv03.5-006", "Charizard ex", 733601),
        ];
        assert!(picked("Pokemon card 006/165 rare", &six_of_165).is_empty());
        // Two different cards, names of equal length, both in the title.
        let same_length = [cand("a-1", "Pikachu", 1), cand("b-1", "Snorlax", 2)];
        assert!(picked("Pikachu Snorlax 1/100", &same_length).is_empty());
    }

    #[test]
    fn normalizes_names_and_titles() {
        assert_eq!(normalize("Farfetch'd"), " farfetch d ");
        assert_eq!(normalize("Charizard-GX"), " charizard gx ");
        assert_eq!(normalize("  Pokémon   151 "), " pokemon 151 ");
    }
    #[test]
    fn celebrations_reprint_does_not_match_vintage_card() {
        let ten_of_102 = [Candidate {
            card_id: "base1-10".into(),
            name: "Mewtwo".into(),
            set_name: "Base Set".into(),
            id_product: 273705,
            cm_name: "Mewtwo [Psychic | Barrier]".into(),
        }];
        // Real eBay title.
        let title = "The Pokémon Company Pokemon TCG Mewtwo 010/102 Celebrations Holo Rare";
        assert!(pick(title, &ten_of_102).is_empty());
        assert_eq!(picked("Mewtwo 10/102 Base Set Holo", &ten_of_102), [273705]);
    }

    #[test]
    fn real_ebay_titles() {
        // From tests/fixtures/ebay_search.json (eBay US, 2026-10-31).
        let rejected = [
            (
                "Flapple Vmax - 082/070 - s5I - Hyper Rare - KOR Korean Pokemon Card",
                "kor",
            ),
            (
                "Pokemon TCG Card BATTLE STYLES 136/163 Deu Excellent from 2021 Reverse Holo",
                "deu",
            ),
            (
                "REVERSE HOLO 4x Luminous Energy x4 - SV02: PAL - 191/193 - Pokemon TCG Playset",
                "quantity",
            ),
            (
                "【PSA 10】 Charizard R :1ED [BW6 012/059] Freeze Bolt Pokemon from Japan",
                "japan",
            ),
        ];
        for (title, reason) in rejected {
            assert_eq!(rejection(title), Some(reason), "{title}");
        }
        let numbered = [
            (
                "ALAKAZAM SPIRIT LINK 90/124 POKEMON FATES COLLIDE LP",
                n("90", 124),
            ),
            (
                "2026 POKEMON MEOWSTIC CHAOS RISING 037/086 ME04 NM FREE S&H",
                n("037", 86),
            ),
            (
                "Pokemon TCG: Arceus LV.X #95/99 Diamond & Pearl Platinum 2009 Holo Rare, LP",
                n("95", 99),
            ),
            (
                "Alolan Rattata 76/149 SM Base Set Reverse Holofoil Pokemon TCG LP",
                n("76", 149),
            ),
            (
                "Basic Psychic Energy 021 SVE: Scarlet & Viole... Reverse Holofoil Pokemon TCG LP",
                None,
            ),
        ];
        for (title, expected) in numbered {
            assert_eq!(rejection(title), None, "{title}");
            assert_eq!(card_number(title), expected, "{title}");
        }
    }
    #[test]
    fn same_card_allows_harmless_extras_only() {
        // All real TCGdex → Cardmarket pairs from our database.
        assert!(same_card(
            "Charizard",
            "Charizard [Energy Burn | Fire Spin]"
        ));
        assert!(same_card(
            "Skarmory",
            "Skarmory Lv.31 [Air Crash | Steel Wing]"
        ));
        assert!(same_card(
            "Ambipom G",
            "Ambipom [G] Lv.40 [Tail Code | Snap Attack]"
        ));
        assert!(same_card(
            "Nidoqueen δ",
            "Nidoqueen δ Delta Species [Invitation | Vengeance]"
        ));
        assert!(same_card("Lightning Energy", "Basic Lightning Energy"));

        assert!(!same_card("Snorlax", "Snorlax VMAX [G-Max Fall]"));
        assert!(!same_card(
            "Kabuto",
            "Kabutops Lv.56 [Primal Shell | Chop Up]"
        ));
        assert!(!same_card(
            "Magmortar",
            "Magmortar LV.X [Torrid Wave | Flame Buster]"
        ));
    }
    #[test]
    fn reads_grades_from_titles() {
        let graded = |grader, value| Grading::Graded(Grade { grader, value });
        let cases = [
            // Real eBay titles.
            (
                "Pokemon TCG PSA 9 Leafeon VMAX 205/203 Evolving Skies Alt Art Secret Holo",
                graded("PSA", 9.0),
            ),
            (
                "CGC 9 MINT Shellder 63/101 EX Dragon Frontiers Reverse Holo Stamped Pokemon Card",
                graded("CGC", 9.0),
            ),
            (
                "2026 POKEMON ASC EN-ASCENDED HEROES ILLUSTRATION RARE #235 TOGEKISS PSA 10",
                graded("PSA", 10.0),
            ),
            (
                "May & Munchlax 002 The Pokemon Weekly Snap Bandai Carddass JPN 2005 CGC 9",
                graded("CGC", 9.0),
            ),
            // Common spellings.
            (
                "Umbreon VMAX 215/203 BGS9.5 Evolving Skies",
                graded("BGS", 9.5),
            ),
            (
                "Charizard 4/102 Base Set PSA Gem Mint 10",
                graded("PSA", 10.0),
            ),
            ("Beckett 9.5 Pikachu ex 238/191", graded("BGS", 9.5)),
            ("Mewtwo 10/102 PSA 7 Near Mint", graded("PSA", 7.0)),
            // Graded, but which grade?
            ("Charizard 4/102 PSA slab", Grading::Unknown),
            ("Graded Charizard ex 199/165", Grading::Unknown),
            // Raw.
            ("Psyduck 054/165 Pokémon 151", Grading::Raw),
            ("Charizard ex 199/165 Pokemon 151 NM", Grading::Raw),
        ];
        for (title, expected) in cases {
            assert_eq!(grading(title), expected, "{title}");
        }
    }
    #[test]
    fn classic_collection_reprints_do_not_match_vintage_cards() {
        let celebi = [Candidate {
            card_id: "neo4-106".into(),
            name: "Shining Celebi".into(),
            set_name: "Neo Destiny".into(),
            id_product: 274449,
            cm_name: "Shining Celebi [Healing Water | Miracle Leaf]".into(),
        }];
        let lugia = [Candidate {
            card_id: "ecard2-149".into(),
            name: "Lugia".into(),
            set_name: "Aquapolis".into(),
            id_product: 274980,
            cm_name: "Lugia [Crystal Type | Psychic | Steam Blast]".into(),
        }];
        // Real eBay titles, alerted against the originals' prices.
        let title = "Pokemon Shining Celebi 106/105 Holofoil NM Classic Collection";
        assert!(pick(title, &celebi).is_empty());
        let title =
            "Crystal Lugia 149/147 30th Celebration Classic Collection Pokemon Card Holo NM";
        assert!(pick(title, &lugia).is_empty());
        // The originals still match.
        assert_eq!(
            picked("Shining Celebi 106/105 Neo Destiny Holo", &celebi),
            [274449]
        );
    }
    #[test]
    fn attacks_must_match_the_cardmarket_product() {
        let attacks = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // Base Set Charizard: Energy Burn is a Pokémon Power, not an attack.
        assert!(attacks_match(
            &attacks(&["Fire Spin"]),
            "Charizard [Energy Burn | Fire Spin]"
        ));
        // Real: TCGdex links Hidden Fates 9/68 to the Shiny Vault reprint of another card.
        let hidden_fates = attacks(&["Flamethrower", "Flare Blitz GX"]);
        assert!(attacks_match(
            &hidden_fates,
            "Charizard GX [Flamethrower | Flare Blitz GX]"
        ));
        assert!(!attacks_match(
            &hidden_fates,
            "Charizard GX [Wing Attack | Crimson Storm | Raging Out GX]"
        ));
        // Spelling differences are normalized; trainers can't be checked.
        assert!(attacks_match(
            &attacks(&["Let's Eat Together"]),
            "Pikachu [Let's Eat Together]"
        ));
        assert!(attacks_match(&attacks(&[]), "Pikachu [Gnaw]"));
        assert!(attacks_match(&attacks(&["Gnaw"]), "Professor's Research"));
    }
}
