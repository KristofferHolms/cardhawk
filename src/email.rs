use std::fmt::Write;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use serde::Deserialize;

use crate::deal::Alert;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmailConfig {
    pub smtp_host: String,
    pub username: String,
    pub password: String,
    pub to: String,
}

pub async fn send(
    config: &EmailConfig,
    subject: &str,
    body: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let message = Message::builder()
        .from(config.username.parse::<Mailbox>()?)
        .to(config.to.parse::<Mailbox>()?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body)?;
    AsyncSmtpTransport::<Tokio1Executor>::relay(&config.smtp_host)?
        .credentials(Credentials::new(
            config.username.clone(),
            config.password.clone(),
        ))
        .build()
        .send(message)
        .await?;
    Ok(())
}

pub fn deals_subject(alerts: &[Alert]) -> String {
    match alerts {
        [one] => format!(
            "cardhawk: {} ({:.0}% below)",
            one.card.name, one.deal.discount_pct
        ),
        _ => format!("cardhawk: {} deals", alerts.len()),
    }
}

pub fn deals_body(alerts: &[Alert]) -> String {
    let mut body = String::new();
    for a in alerts {
        let graded = a
            .grade
            .map(|g| {
                format!(
                    "Graded:     {} {} (compared with the raw card's price)\n",
                    g.grader, g.value
                )
            })
            .unwrap_or_default();
        let condition = a
            .condition
            .map(|c| format!("Condition:  {c} (reference adjusted for it)\n"))
            .unwrap_or_default();
        let _ = write!(
            body,
            "Pokémon · {} ({})\n\
            eBay title: {}\n\
            {}{}\
            Listing:    {:.0} DKK incl. shipping and any import VAT\n\
            Reference:  {:.0} DKK (Cardmarket, lowest of trend/30-day avg)\n\
            Margin:     {:.0}% below reference, ~{:.0} DKK profit after resale costs\n\
            {}\n\n",
            a.card.name,
            a.card.set_name,
            a.item.title,
            graded,
            condition,
            a.deal.cost_dkk,
            a.deal.reference_dkk,
            a.deal.discount_pct,
            a.deal.profit_dkk,
            a.item.item_web_url,
        );
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Candidate;
    use crate::ebay::Item;
    use crate::money::Deal;

    fn item() -> Item {
        serde_json::from_value(serde_json::json!({
            "itemId": "v1|1|0",
            "title": "Charizard ex 199/165 Pokemon 151 SIR",
            "price": {"value": "1429.00", "currency": "DKK"},
            "itemWebUrl": "https://www.ebay.com/itm/1",
            "itemCreationDate": "2026-10-31T13:39:00.000Z"
        }))
        .unwrap()
    }

    fn alert(item: &Item) -> Alert<'_> {
        Alert {
            item,
            card: Candidate {
                card_id: "sv03.5-199".into(),
                name: "Charizard ex".into(),
                set_name: "151".into(),
                id_product: 733794,
                cm_name: "Charizard ex [Brave Wing | Explosive Vortex]".into(),
            },
            deal: Deal {
                cost_dkk: 1449.0,
                reference_dkk: 2532.74,
                discount_pct: 42.79,
                profit_dkk: 937.11,
            },
            grade: None,
            condition: None,
        }
    }

    #[test]
    fn body_has_everything_the_alert_rules_ask_for() {
        let item = item();
        let body = deals_body(&[alert(&item)]);
        for expected in [
            "Pokémon · Charizard ex (151)",
            "eBay title: Charizard ex 199/165 Pokemon 151 SIR",
            "Listing:    1449 DKK",
            "Reference:  2533 DKK",
            "Margin:     43% below reference, ~937 DKK profit",
            "https://www.ebay.com/itm/1",
        ] {
            assert!(body.contains(expected), "missing {expected:?} in:\n{body}");
        }
        // Blocks follow each other cleanly: no stray indentation between deals.
        let two = deals_body(&[alert(&item), alert(&item)]);
        assert_eq!(two, body.repeat(2));
        assert!(!two.lines().any(|l| l.starts_with(' ')), "{two}");
    }

    #[test]
    fn subject_names_a_single_deal_or_counts_several() {
        let item = item();
        assert_eq!(
            deals_subject(&[alert(&item)]),
            "cardhawk: Charizard ex (43% below)"
        );
        assert_eq!(
            deals_subject(&[alert(&item), alert(&item)]),
            "cardhawk: 2 deals"
        );
    }
    #[test]
    fn body_marks_graded_cards() {
        let item = item();
        let mut graded = alert(&item);
        graded.grade = Some(crate::matcher::Grade {
            grader: "PSA",
            value: 10.0,
        });
        let body = deals_body(&[graded]);
        assert!(body.contains("eBay title: Charizard ex 199/165 Pokemon 151 SIR\nGraded:     PSA 10 (compared with"), "{body}");
        // Raw cards get no "Graded" line.
        assert!(!deals_body(&[alert(&item)]).contains("Graded"));
    }
    #[test]
    fn body_shows_condition() {
        let item = item();
        let mut played = alert(&item);
        played.condition = Some(crate::ebay::Condition::Excellent);
        let body = deals_body(&[played]);
        assert!(
            body.contains(
                "\nCondition:  Lightly played (Excellent) (reference adjusted for it)\nListing:"
            ),
            "{body}"
        );
    }
}
