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
}
