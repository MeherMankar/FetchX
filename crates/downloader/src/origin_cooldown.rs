use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use reqwest::{Response, StatusCode, Url, header::RETRY_AFTER};

use crate::retry::retry_after_delay;

const DEFAULT_RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(1);
const MAX_RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(10 * 60);
const MAX_TRACKED_ORIGINS: usize = 512;

#[derive(Clone, Debug, Default)]
pub struct HttpOriginCooldowns {
    deadlines: Arc<Mutex<HashMap<String, Instant>>>,
}

impl HttpOriginCooldowns {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn record_response(&self, requested_url: &Url, response: &Response) {
        if !matches!(
            response.status(),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        ) {
            return;
        }

        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(retry_after_delay)
            .unwrap_or(DEFAULT_RATE_LIMIT_COOLDOWN)
            .min(MAX_RATE_LIMIT_COOLDOWN);

        self.record(requested_url, retry_after);
        self.record(response.url(), retry_after);
    }

    pub(crate) fn remaining(&self, url: &Url) -> Option<Duration> {
        let key = url.origin().ascii_serialization();
        let mut deadlines = self
            .deadlines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let deadline = deadlines.get(&key).copied()?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            deadlines.remove(&key);
            None
        } else {
            Some(remaining)
        }
    }

    fn record(&self, url: &Url, delay: Duration) {
        let delay = delay.min(MAX_RATE_LIMIT_COOLDOWN);
        if delay.is_zero() {
            return;
        }
        let Some(deadline) = Instant::now().checked_add(delay) else {
            return;
        };
        let key = url.origin().ascii_serialization();
        let mut deadlines = self
            .deadlines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        deadlines.retain(|_, existing| *existing > now);
        if !deadlines.contains_key(&key)
            && deadlines.len() >= MAX_TRACKED_ORIGINS
            && let Some(expiring_origin) = deadlines
                .iter()
                .min_by_key(|(_, existing)| *existing)
                .map(|(origin, _)| origin.clone())
        {
            deadlines.remove(&expiring_origin);
        }
        deadlines
            .entry(key)
            .and_modify(|existing| *existing = (*existing).max(deadline))
            .or_insert(deadline);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use reqwest::Url;

    use super::{HttpOriginCooldowns, MAX_RATE_LIMIT_COOLDOWN};

    #[test]
    fn cooldown_is_shared_by_clones_and_scoped_to_the_origin() {
        let cooldowns = HttpOriginCooldowns::new();
        let clone = cooldowns.clone();
        let url = Url::parse("https://example.test:8443/file?a=1").expect("valid URL");
        let same_origin = Url::parse("https://example.test:8443/other").expect("valid URL");
        let other_port = Url::parse("https://example.test/file").expect("valid URL");

        cooldowns.record(&url, Duration::from_secs(3));

        assert!(clone.remaining(&same_origin).is_some());
        assert_eq!(clone.remaining(&other_port), None);
    }

    #[test]
    fn cooldown_deadlines_are_capped() {
        let cooldowns = HttpOriginCooldowns::new();
        let url = Url::parse("https://example.test/file").expect("valid URL");
        cooldowns.record(&url, Duration::from_secs(60 * 60));

        assert!(
            cooldowns
                .remaining(&url)
                .is_some_and(|remaining| remaining <= MAX_RATE_LIMIT_COOLDOWN)
        );
    }

    #[tokio::test]
    async fn retry_after_response_cools_the_requested_origin_for_all_clones()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept local request");
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).await;
            stream
                .write_all(
                    b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 30\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .expect("write local response");
        });

        let url = Url::parse(&format!("http://{address}/file"))?;
        let response = reqwest::Client::new().get(url.clone()).send().await?;
        let cooldowns = HttpOriginCooldowns::new();
        let shared = cooldowns.clone();
        cooldowns.record_response(&url, &response);

        let another_path = Url::parse(&format!("http://{address}/another"))?;
        assert!(
            shared
                .remaining(&another_path)
                .is_some_and(|remaining| remaining > Duration::from_secs(29))
        );
        server.await?;
        Ok(())
    }
}
