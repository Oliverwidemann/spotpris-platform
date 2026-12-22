//! HTTP mod Energi Data Service, med genforsøg ved rate limit og netværksfejl.

use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;

const BASE_URL: &str = "https://api.energidataservice.dk/dataset";
/// Genforsøg ved netværksfejl og serverfejl (5xx).
const MAX_ERROR_RETRIES: u32 = 3;
/// Genforsøg ved HTTP 429, og den længste ventetid vi accepterer ad gangen.
const MAX_RATE_LIMIT_RETRIES: u32 = 5;
const MAX_WAIT_SECONDS: u64 = 600;
/// Et helt backfill fylder ca. 10 MB; ureq stopper som standard ved 10 MB.
const MAX_BODY_BYTES: u64 = 200 * 1024 * 1024;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        // Vi vil selv læse svaret ved 429, så statuskoder må ikke blive til fejl.
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(600)))
        .user_agent("spotpris-ingest")
        .build()
        .into()
}

/// Henter det rå JSON-svar for [from, to). Datoerne er danske.
pub fn fetch(
    agent: &ureq::Agent,
    dataset: &str,
    area: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<String> {
    let url = format!("{BASE_URL}/{dataset}");
    let filter = format!(r#"{{"PriceArea":["{area}"]}}"#);
    let mut errors = 0;
    let mut rate_limits = 0;

    loop {
        let response = agent
            .get(&url)
            .query("start", from.to_string())
            .query("end", to.to_string())
            .query("filter", &filter)
            .query("limit", "0")
            .call()
            .and_then(|mut response| {
                let status = response.status().as_u16();
                let body = response
                    .body_mut()
                    .with_config()
                    .limit(MAX_BODY_BYTES)
                    .read_to_string()?;
                Ok((status, body))
            });

        let problem = match response {
            Ok((200, body)) => return Ok(body),
            Ok((429, body)) => {
                rate_limits += 1;
                let wait = retry_after_seconds(&body);
                if rate_limits > MAX_RATE_LIMIT_RETRIES || wait > MAX_WAIT_SECONDS {
                    bail!("{dataset}: rate limit, API'et beder om {wait} s; giver op");
                }
                eprintln!("  rate limit, venter {wait} s");
                thread::sleep(Duration::from_secs(wait));
                continue;
            }
            Ok((status, body)) if status >= 500 => format!("HTTP {status}: {}", shorten(&body)),
            Ok((status, body)) => bail!("{dataset}: HTTP {status}: {}", shorten(&body)),
            Err(error) => error.to_string(),
        };

        errors += 1;
        if errors > MAX_ERROR_RETRIES {
            return Err(anyhow::anyhow!(problem))
                .with_context(|| format!("{dataset}: opgav efter {MAX_ERROR_RETRIES} genforsøg"));
        }
        let wait = 2u64.pow(errors);
        eprintln!("  {problem}; prøver igen om {wait} s");
        thread::sleep(Duration::from_secs(wait));
    }
}

/// Finder "N seconds" i svaret fra en 429. Ellers ventes et minut.
fn retry_after_seconds(body: &str) -> u64 {
    let words: Vec<&str> = body.split_whitespace().collect();
    words
        .windows(2)
        .find(|pair| pair[1].starts_with("second"))
        .and_then(|pair| pair[0].parse::<u64>().ok())
        // Lidt ekstra, så vi ikke rammer grænsen igen med det samme.
        .map_or(60, |seconds| seconds.saturating_add(2))
}

fn shorten(body: &str) -> String {
    body.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_waiting_time_from_the_response() {
        let body = r#"{"message":"Rate limit is exceeded. Try again in 37 seconds."}"#;
        assert_eq!(retry_after_seconds(body), 39);
        assert_eq!(retry_after_seconds("Too Many Requests"), 60);
    }
}
