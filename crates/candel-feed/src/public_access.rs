// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! A per-venue bound for unauthenticated public market data. The same quota
//! covers metadata and historical candles across cloned routers; never rotate
//! hosts, keys or origins after a restriction.
use crate::{
    catalog::Book,
    catalog_cache::SharedPause,
    stocks::{request_with_hint, HttpFailure},
    FeedError,
};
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
    shared: Option<SharedPause>,
}
#[derive(Debug, Clone, Copy)]
pub(crate) enum Route {
    General,
    ExactStock,
    ExactEtf,
}
impl Route {
    fn book(self) -> Option<Book> {
        match self {
            Self::General => None,
            Self::ExactStock => Some(Book::Stocks),
            Self::ExactEtf => Some(Book::Etfs),
        }
    }
    fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::ExactStock => 1,
            Self::ExactEtf => 2,
        }
    }
}
type Holds = [Option<(Instant, Duration)>; 3];
#[derive(Debug)]
struct State {
    pause: Mutex<Holds>,
    permits: Semaphore,
}
impl PublicAccess {
    pub(crate) fn new(provider: &'static str) -> Self {
        Self {
            provider,
            shared: None,
            state: Arc::new(State {
                pause: Mutex::new([None; 3]),
                permits: Semaphore::new(2),
            }),
        }
    }
    pub(crate) fn with_td_quota(provider: &'static str, shared: SharedPause) -> Self {
        Self {
            shared: Some(shared),
            ..Self::new(provider)
        }
    }
    fn check(&self, route: Route) -> Result<(), FeedError> {
        let mut p = self
            .state
            .pause
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut longest = self
            .shared
            .as_ref()
            .map(|q| q.remaining(route.book()))
            .unwrap_or_default();
        for i in [0, route.index()] {
            if let Some((t, d)) = p[i] {
                let left = d.saturating_sub(t.elapsed());
                if left.is_zero() {
                    p[i] = None
                } else {
                    longest = longest.max(left)
                }
            }
        }
        if longest.is_zero() {
            Ok(())
        } else {
            Err(FeedError::Cooldown {
                provider: self.provider,
                seconds: longest
                    .as_secs()
                    .saturating_add(u64::from(longest.subsec_nanos() != 0)),
            })
        }
    }
    fn hold(&self, route: Route, delay: Duration) {
        let mut p = self
            .state
            .pause
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let target = &mut p[route.index()];
        if target.is_none_or(|(t, d)| d.saturating_sub(t.elapsed()) < delay) {
            *target = Some((Instant::now(), delay));
        }
    }
    pub(crate) async fn get(&self, req: RequestBuilder, max: usize) -> Result<Vec<u8>, FeedError> {
        self.get_decoded(req, max, Route::General, |raw, _| Ok(raw))
            .await
    }
    /// For fixed endpoints that can signal errors inside HTTP-200 responses.
    /// The decoder preserves Retry-After only on recognized quota or 503 errors.
    pub(crate) async fn get_decoded<T>(
        &self,
        req: RequestBuilder,
        max: usize,
        route: Route,
        decode: impl FnOnce(Vec<u8>, Option<Duration>) -> Result<T, HttpFailure>,
    ) -> Result<T, FeedError> {
        self.check(route)?;
        let _admit = self
            .state
            .permits
            .try_acquire()
            .map_err(|_| FeedError::Busy(self.provider))?;
        let result = match request_with_hint(req, self.provider, max).await {
            Ok((raw, hint)) => decode(raw, hint),
            Err(f) => Err(f),
        };
        result.map_err(|f| {
            if matches!(f.kind, FeedError::RateLimited(_)) {
                if let Some(q) = &self.shared {
                    q.note(None, true, f.retry_after.unwrap_or(Duration::from_secs(60)));
                }
                self.hold(
                    Route::General,
                    f.retry_after
                        .unwrap_or(Duration::from_secs(60))
                        .max(Duration::from_secs(1)),
                );
            } else if let Some(wait) = f.retry_after {
                if let Some(q) = &self.shared {
                    q.note(route.book(), false, wait);
                }
                self.hold(route, wait.max(Duration::from_secs(1)));
            }
            f.kind
        })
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
