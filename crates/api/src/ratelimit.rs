//! Limitation de débit (SE-06, SE-10) : fenêtre fixe d'une minute par clé (IP ou
//! utilisateur). Redis si `REDIS_URL` est défini (partagé entre instances), sinon mémoire.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct RateLimiter {
    redis: Option<redis::aio::ConnectionManager>,
    local: Mutex<HashMap<String, (u64, u32)>>,
}

fn minute() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0)
}

impl RateLimiter {
    pub async fn new(redis_url: Option<&str>) -> Self {
        let redis = match redis_url {
            Some(u) => match redis::Client::open(u) {
                Ok(c) => match tokio::time::timeout(std::time::Duration::from_secs(3), redis::aio::ConnectionManager::new(c)).await {
                    Ok(Ok(m)) => Some(m),
                    _ => {
                        tracing::warn!("Redis injoignable : limitation de débit en mémoire");
                        None
                    }
                },
                Err(e) => {
                    tracing::warn!(error = %e, "REDIS_URL invalide");
                    None
                }
            },
            None => None,
        };
        Self { redis, local: Mutex::new(HashMap::new()) }
    }

    pub fn backend(&self) -> &'static str {
        if self.redis.is_some() { "redis" } else { "memory" }
    }

    /// Renvoie `true` si la requête est autorisée.
    pub async fn check(&self, key: &str, limit: u32) -> bool {
        let m = minute();
        if let Some(r) = &self.redis {
            let mut c = r.clone();
            let k = format!("studio:rl:{key}:{m}");
            let res: redis::RedisResult<(u32, ())> = redis::pipe().atomic().incr(&k, 1u32).expire(&k, 70).query_async(&mut c).await;
            match res {
                Ok((n, _)) => return n <= limit,
                Err(e) => tracing::warn!(error = %e, "Redis : repli mémoire pour la limitation de débit"),
            }
        }
        let mut g = self.local.lock().unwrap_or_else(|p| p.into_inner());
        if g.len() > 50_000 {
            g.retain(|_, v| v.0 == m);
        }
        let e = g.entry(key.to_owned()).or_insert((m, 0));
        if e.0 != m {
            *e = (m, 0);
        }
        e.1 += 1;
        e.1 <= limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_window() {
        let r = RateLimiter::new(None).await;
        for _ in 0..5 {
            assert!(r.check("ip:1", 5).await);
        }
        assert!(!r.check("ip:1", 5).await);
        assert!(r.check("ip:2", 5).await);
    }
}
