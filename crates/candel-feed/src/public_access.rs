// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! A per-venue bound for unauthenticated public market data. The same quota
//! covers metadata and historical candles across cloned routers; never rotate
//! hosts, keys or origins after a restriction.
use crate::{stocks::request_checked, FeedError};
use reqwest::RequestBuilder;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

#[derive(Debug, Clone)]
pub(crate) struct PublicAccess {
    provider: &'static str,
    state: Arc<State>,
}
#[derive(Debug)]
struct State {
    pause: Mutex<Option<(Instant, Duration)>>,
    permits: Semaphore,
}
impl PublicAccess {
    pub(crate) fn new(provider: &'static str) -> Self {
        Self {
            provider,
            state: Arc::new(State {
                pause: Mutex::new(None),
                permits: Semaphore::new(2),
            }),
        }
    }
    fn check(&self) -> Result<(), FeedError> {
        let mut pause = self
            .state
            .pause
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((start, delay)) = *pause {
            let left = delay.saturating_sub(start.elapsed());
            if !left.is_zero() {
                return Err(FeedError::Cooldown {
                    provider: self.provider,
                    seconds: left
                        .as_secs()
                        .saturating_add(u64::from(left.subsec_nanos() != 0)),
                });
            }
            *pause = None;
        }
        Ok(())
    }
    fn hold(&self, delay: Duration) {
        let mut p = self
            .state
            .pause
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if p.is_none_or(|(t, d)| d.saturating_sub(t.elapsed()) < delay) {
            *p = Some((Instant::now(), delay));
        }
    }
    pub(crate) async fn get(&self, req: RequestBuilder, max: usize) -> Result<Vec<u8>, FeedError> {
        self.check()?;
        let _admit = self
            .state
            .permits
            .try_acquire()
            .map_err(|_| FeedError::Busy(self.provider))?;
        match request_checked(req, self.provider, max).await {
            Ok(raw) => Ok(raw),
            Err(failure) => {
                if let Some(d) = failure.retry_after {
                    self.hold(d.max(Duration::from_secs(1)));
                } else if matches!(failure.kind, FeedError::RateLimited(_)) {
                    self.hold(Duration::from_secs(60));
                }
                Err(failure.kind)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    #[tokio::test]
    async fn quota_state_is_shared_for_true_http_limits_without_switching_endpoints() {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = server.local_addr().unwrap();
        let job = tokio::spawn(async move {
            let (mut client, _) = server.accept().await.unwrap();
            let mut buf = [0; 512];
            let _ = client.read(&mut buf).await;
            client.write_all(b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 172800\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
        });
        let g = PublicAccess::new("source fixture");
        let h = g.clone();
        let client = reqwest::Client::new();
        assert!(matches!(
            g.get(client.get(format!("http://{addr}/prices")), 4096)
                .await,
            Err(FeedError::Unavailable("source fixture"))
        ));
        job.await.unwrap();
        assert!(matches!(
            h.get(client.get(format!("http://{addr}/products")), 4096)
                .await,
            Err(FeedError::Cooldown {
                seconds: 172799..=172800,
                ..
            })
        ));
    }
}
