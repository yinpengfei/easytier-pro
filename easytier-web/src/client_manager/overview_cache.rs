//! Session-local telemetry snapshots. HTTP readers never wait for a device RPC.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use dashmap::DashMap;
use easytier::proto::{
    api::manage::{CollectNetworkInfoRequest, NetworkInstanceRunningInfoMap},
    rpc_types::controller::BaseController,
};
use tokio::task::JoinSet;

use super::session::Session;

const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const WATCH_TIMEOUT: Duration = Duration::from_secs(30);
const STALE_AFTER: Duration = Duration::from_secs(15);
const RPC_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_IN_FLIGHT: usize = 8;

#[derive(Debug, Clone, Default)]
pub struct InstanceStats {
    pub running: bool,
    pub virtual_ipv4: Option<(std::net::Ipv4Addr, u32)>,
    pub nat_type: String,
    pub public_ips: Vec<String>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub peer_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OverviewSnapshot {
    pub instances: HashMap<String, InstanceStats>,
    pub updated_at: Option<String>,
    sampled_at: Option<Instant>,
}

impl OverviewSnapshot {
    pub fn is_stale(&self) -> bool {
        self.sampled_at.is_none_or(|at| at.elapsed() > STALE_AFTER)
    }
}

#[derive(Debug, Default)]
struct CacheState {
    snapshot: OverviewSnapshot,
    requested_at: Option<Instant>,
    attempted_at: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct OverviewCache(Mutex<CacheState>);

impl OverviewCache {
    pub fn read(&self) -> OverviewSnapshot {
        let mut state = self.0.lock().unwrap();
        state.requested_at = Some(Instant::now());
        state.snapshot.clone()
    }

    fn begin_refresh(&self) -> bool {
        let mut state = self.0.lock().unwrap();
        if state
            .requested_at
            .is_none_or(|at| at.elapsed() > WATCH_TIMEOUT)
            || state
                .attempted_at
                .is_some_and(|at| at.elapsed() < REFRESH_INTERVAL)
        {
            return false;
        }
        state.attempted_at = Some(Instant::now());
        true
    }

    fn update(&self, info: NetworkInstanceRunningInfoMap) {
        let mut instances = HashMap::new();
        for (id, info) in info.map {
            let mut stats = InstanceStats {
                running: info.running,
                peer_count: info.peers.len(),
                ..Default::default()
            };
            if let Some(node) = info.my_node_info {
                stats.virtual_ipv4 = node.virtual_ipv4.and_then(|inet| {
                    let addr: std::net::Ipv4Addr = inet.address?.into();
                    (!addr.is_unspecified() && inet.network_length <= 32)
                        .then_some((addr, inet.network_length))
                });
                if let Some(stun) = node.stun_info {
                    stats.nat_type = format!(
                        "{:?}",
                        easytier::proto::common::NatType::try_from(stun.udp_nat_type)
                            .unwrap_or_default()
                    );
                    stats.public_ips = stun.public_ip;
                }
            }
            for conn in info.peers.iter().flat_map(|peer| &peer.conns) {
                if let Some(counts) = &conn.stats {
                    stats.rx_bytes = stats.rx_bytes.saturating_add(counts.rx_bytes);
                    stats.tx_bytes = stats.tx_bytes.saturating_add(counts.tx_bytes);
                }
            }
            instances.insert(id, stats);
        }
        self.0.lock().unwrap().snapshot = OverviewSnapshot {
            instances,
            updated_at: Some(chrono::Utc::now().to_rfc3339()),
            sampled_at: Some(Instant::now()),
        };
    }
}

pub async fn run(sessions: Arc<DashMap<url::Url, Arc<Session>>>) {
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut jobs = JoinSet::new();
    loop {
        tick.tick().await;
        while jobs.try_join_next().is_some() {}
        // Clone handles before spawning; never keep a DashMap guard across an await.
        let current = sessions
            .iter()
            .map(|entry| entry.value().clone())
            .collect::<Vec<_>>();
        for session in current {
            if jobs.len() >= MAX_IN_FLIGHT {
                break;
            }
            if !session.is_running() || !session.overview.begin_refresh() {
                continue;
            }
            jobs.spawn(async move {
                let result = tokio::time::timeout(RPC_TIMEOUT, async {
                    // Authentication and instance membership come from the accepted heartbeat.
                    let req = session.get_heartbeat_req().await?;
                    if session.get_token().await.is_none() {
                        return None;
                    }
                    if req.running_network_instances.is_empty() {
                        return Some(NetworkInstanceRunningInfoMap::default());
                    }
                    session
                        .scoped_rpc_client()
                        .collect_network_info(
                            BaseController::default(),
                            CollectNetworkInfoRequest {
                                inst_ids: req.running_network_instances,
                            },
                        )
                        .await
                        .ok()?
                        .info
                })
                .await;
                if let Ok(Some(info)) = result {
                    session.overview.update(info);
                }
                // Failure retains the last successful snapshot and its original timestamp.
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use easytier::proto::api::manage::NetworkInstanceRunningInfo;

    #[test]
    fn pro_overview_cache_coalesces_readers_and_pauses_without_watchers() {
        let cache = OverviewCache::default();
        assert!(!cache.begin_refresh());
        assert!(cache.read().is_stale());
        assert!(cache.begin_refresh());
        for _ in 0..100 {
            cache.read();
            assert!(!cache.begin_refresh());
        }
        let mut state = cache.0.lock().unwrap();
        state.attempted_at = Some(Instant::now() - REFRESH_INTERVAL);
        state.requested_at = Some(Instant::now() - WATCH_TIMEOUT - Duration::from_secs(1));
        drop(state);
        assert!(!cache.begin_refresh());
    }

    #[test]
    fn pro_overview_cache_isolates_sessions_and_keeps_failed_sample_age() {
        let cache = OverviewCache::default();
        let other_session = OverviewCache::default();
        cache.update(NetworkInstanceRunningInfoMap {
            map: [("instance-a".into(), NetworkInstanceRunningInfo::default())].into(),
        });
        let first = cache.read();
        assert!(!first.is_stale());
        assert!(first.instances.contains_key("instance-a"));
        assert!(other_session.read().instances.is_empty());
        cache.0.lock().unwrap().snapshot.sampled_at =
            Some(Instant::now() - STALE_AFTER - Duration::from_secs(1));
        // A failed refresh does not call update. Reading must not make old telemetry fresh.
        let old = cache.read();
        assert!(old.is_stale());
        assert_eq!(old.updated_at, first.updated_at);
        cache.update(NetworkInstanceRunningInfoMap::default());
        assert!(cache.read().instances.is_empty());
    }
}
