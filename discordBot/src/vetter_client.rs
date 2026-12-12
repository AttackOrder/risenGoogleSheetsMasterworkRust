//! Calls the server backend's `/vet` endpoint.
//!
//! All requests from the Discord bot go through a shared FIFO queue so concurrent
//! commands (`/vet`, `/checkgrowth`, `/replacemember`, `/subin`) execute one at a time
//! without piling up simultaneous HTTP requests or exhausting per-request timeouts.

use anyhow::{Context, Result};
use risen_shared::vetting::{PlayerToVet, VetRequest, VetResponse, VetRules};
use risen_shared::RiotId;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const RETRY_DELAY: Duration = Duration::from_secs(3);

#[derive(Clone)]
pub struct VetterClient {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    /// Serializes `/vet` HTTP calls in FIFO order across all Discord commands.
    queue: Arc<Mutex<()>>,
    /// Number of callers currently queued or executing a `/vet` request.
    in_flight: Arc<AtomicUsize>,
    /// Minimum pause between consecutive `/vet` calls on the bot side (if non-zero).
    min_gap: Duration,
    last_done: Arc<Mutex<Option<Instant>>>,
}

struct InFlightGuard(Arc<AtomicUsize>);

impl InFlightGuard {
    fn enter(counter: &Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(counter))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl VetterClient {
    pub fn new(base_url: &str, api_key: Option<String>) -> Result<Self> {
        Ok(Self {
            // A full team or multi-account check can take several minutes; Discord allows 15.
            http: reqwest::Client::builder().timeout(Duration::from_secs(14 * 60)).build()?,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            queue: Arc::new(Mutex::new(())),
            in_flight: Arc::new(AtomicUsize::new(0)),
            min_gap: Duration::ZERO,
            last_done: Arc::new(Mutex::new(None)),
        })
    }

    /// Sets an optional minimum gap between consecutive `/vet` HTTP requests.
    #[cfg(test)]
    pub fn with_min_gap(mut self, min_gap: Duration) -> Self {
        self.min_gap = min_gap;
        self
    }

    /// How many vetting requests are currently running or waiting in the queue.
    pub fn queued_count(&self) -> usize {
        self.in_flight.load(Ordering::SeqCst)
    }

    /// Vets players given as (slot label, accounts), waiting in a FIFO queue if another
    /// command is already vetting.
    pub async fn vet(&self, players: Vec<(String, Vec<RiotId>)>, rules: VetRules) -> Result<VetResponse> {
        let _in_flight = InFlightGuard::enter(&self.in_flight);
        let _turn = self.queue.lock().await;

        if !self.min_gap.is_zero() {
            let last = *self.last_done.lock().await;
            if let Some(at) = last {
                let elapsed = at.elapsed();
                if elapsed < self.min_gap {
                    tokio::time::sleep(self.min_gap - elapsed).await;
                }
            }
        }

        let body = VetRequest {
            players: players
                .into_iter()
                .map(|(slot, accounts)| PlayerToVet { slot, accounts, input: None })
                .collect(),
            rules: Some(rules),
        };

        let result = self.send_with_retry(&body).await;
        *self.last_done.lock().await = Some(Instant::now());
        result
    }

    /// Sends the request, trying once more if the backend is busy or unreachable. A timeout isn't
    /// retried: the backend may still be working on it, and everyone behind it in the queue waits.
    async fn send_with_retry(&self, body: &VetRequest) -> Result<VetResponse> {
        let url = format!("{}/vet", self.base_url);
        for attempt in 0..2 {
            let mut req = self.http.post(&url).json(body);
            if let Some(key) = &self.api_key {
                req = req.bearer_auth(key);
            }
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let text = resp.text().await.unwrap_or_default();
                    let transient = matches!(status.as_u16(), 429 | 502 | 503);
                    if transient && attempt == 0 {
                        tracing::warn!("autovetter returned {status}; retrying in {}s", RETRY_DELAY.as_secs());
                        tokio::time::sleep(RETRY_DELAY).await;
                        continue;
                    }
                    anyhow::ensure!(status.is_success(), "the autovetter returned {status}: {text}");
                    return serde_json::from_str(&text).context("reading the autovetter's answer");
                }
                Err(err) if attempt == 0 && err.is_connect() && !err.is_timeout() => {
                    tracing::warn!("autovetter request failed ({err}); retrying in {}s", RETRY_DELAY.as_secs());
                    tokio::time::sleep(RETRY_DELAY).await;
                }
                Err(err) if err.is_timeout() => {
                    return Err(err).context("the autovetter (server backend) took too long to answer");
                }
                Err(err) => {
                    return Err(err).context("could not reach the autovetter (server backend)");
                }
            }
        }
        unreachable!("loop always returns on attempt 1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use risen_shared::vetting::VetStatus;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_backend(
        active: Arc<AtomicUsize>,
        max_active: Arc<AtomicUsize>,
        delay: Duration,
        fail_first_with: Option<u16>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let active = Arc::clone(&active);
                let max_active = Arc::clone(&max_active);
                let calls = Arc::clone(&calls);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(cur, Ordering::SeqCst);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    let call_idx = calls.fetch_add(1, Ordering::SeqCst);
                    active.fetch_sub(1, Ordering::SeqCst);

                    let (status_line, body) = if call_idx == 0 {
                        if let Some(code) = fail_first_with {
                            (format!("HTTP/1.1 {code} Busy"), "{\"error\":\"busy\"}".to_string())
                        } else {
                            (
                                "HTTP/1.1 200 OK".to_string(),
                                serde_json::to_string(&VetResponse {
                                    status: VetStatus::Approved,
                                    players: Vec::new(),
                                })
                                .unwrap(),
                            )
                        }
                    } else {
                        (
                            "HTTP/1.1 200 OK".to_string(),
                            serde_json::to_string(&VetResponse {
                                status: VetStatus::Approved,
                                players: Vec::new(),
                            })
                            .unwrap(),
                        )
                    };
                    let resp = format!(
                        "{status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn concurrent_vet_calls_are_serialized_and_paced() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let base = spawn_mock_backend(Arc::clone(&active), Arc::clone(&max_active), Duration::from_millis(40), None).await;
        let client = VetterClient::new(&base, None).unwrap().with_min_gap(Duration::from_millis(40));

        let id = RiotId::parse("SCK#goat").unwrap();
        let rules = VetRules::for_split(2027);
        let start = Instant::now();
        let (r1, r2, r3) = tokio::join!(
            client.vet(vec![("Top".into(), vec![id.clone()])], rules.clone()),
            client.vet(vec![("Mid".into(), vec![id.clone()])], rules.clone()),
            client.vet(vec![("Sup".into(), vec![id])], rules),
        );
        r1.unwrap();
        r2.unwrap();
        r3.unwrap();

        assert_eq!(max_active.load(Ordering::SeqCst), 1, "requests must run one at a time");
        assert_eq!(client.queued_count(), 0);
        // 3 calls * 40ms work + 2 * 40ms gap >= 200ms (allow slight timer slack).
        assert!(start.elapsed() >= Duration::from_millis(160), "elapsed {:?}", start.elapsed());
    }

    #[tokio::test]
    async fn a_timeout_is_not_retried() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let base = spawn_mock_backend(active, Arc::clone(&max_active), Duration::from_secs(30), None).await;
        let mut client = VetterClient::new(&base, None).unwrap();
        client.http = reqwest::Client::builder().timeout(Duration::from_millis(300)).build().unwrap();
        let id = RiotId::parse("SCK#goat").unwrap();
        let start = Instant::now();
        let err = client.vet(vec![("Top".into(), vec![id])], VetRules::for_split(2027)).await.unwrap_err();
        assert!(err.to_string().contains("took too long"), "{err:#}");
        assert!(start.elapsed() < RETRY_DELAY, "no second try");
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
        assert_eq!(client.queued_count(), 0, "the next request can go");
    }

    #[tokio::test]
    async fn retries_once_on_429() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let base = spawn_mock_backend(active, max_active, Duration::ZERO, Some(429)).await;
        let client = VetterClient::new(&base, None).unwrap();
        let id = RiotId::parse("SCK#goat").unwrap();
        let resp = client.vet(vec![("Top".into(), vec![id])], VetRules::for_split(2027)).await.unwrap();
        assert_eq!(resp.status, VetStatus::Approved);
        assert_eq!(client.queued_count(), 0);
    }
}
