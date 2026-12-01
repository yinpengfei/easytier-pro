use std::{
    collections::HashMap,
    net::Ipv4Addr,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use rand::Rng as _;

use crate::{
    common::{
        PeerId,
        config::{RoutePolicyConfig, ipv4_matches_pattern},
    },
    tunnel::packet_def::{PacketType, ZCPacket},
};

use super::peer_map::PeerMap;

const TICK: Duration = Duration::from_millis(200);
const ACTIVE: Duration = Duration::from_secs(5);
const STANDBY: Duration = Duration::from_secs(30);
const IDLE: Duration = Duration::from_secs(60);
const ACTIVE_MAX_AGE: Duration = Duration::from_secs(75);
const IDLE_AFTER: Duration = Duration::from_secs(300);
const FAST: Duration = Duration::from_secs(1);
const TIMEOUT: Duration = Duration::from_secs(2);
const SWITCH_FRESH: Duration = Duration::from_secs(5);
const RECOVERY: Duration = Duration::from_secs(30);
const COOLDOWN: Duration = Duration::from_secs(60);
const MAX_MISSES: u8 = 3;
// Two probes per 200 ms tick, with no catch-up after a stall.
const PROBES_PER_TICK: usize = 2;

pub(super) type PathKey = [Ipv4Addr; 4];

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Relay(PeerId, usize),
    Checking,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Path {
    source: PeerId,
    relay: PeerId,
    destination: PeerId,
}

#[derive(Clone, Copy)]
struct Pending {
    nonce: u64,
    sent: Instant,
}

struct Candidate {
    path: Option<Path>,
    last_good: Option<Instant>,
    healthy_since: Option<Instant>,
    successes: u8,
    misses: u8,
    pending: Option<Pending>,
    due: Instant,
}

impl Candidate {
    fn new(now: Instant, path: Option<Path>) -> Self {
        Self {
            path,
            last_good: None,
            healthy_since: None,
            successes: 0,
            misses: 0,
            pending: None,
            due: now,
        }
    }

    fn miss(&mut self, now: Instant, sent: Instant) {
        self.pending = None;
        self.misses = self.misses.saturating_add(1);
        self.healthy_since = None;
        self.successes = 0;
        let delay = match self.misses {
            0..=2 => {
                self.due = now.max(sent + FAST);
                return;
            }
            3 => ACTIVE,
            4 => Duration::from_secs(15),
            5 => STANDBY,
            _ => IDLE,
        };
        self.due = now + delay;
    }

    fn eligible(&self) -> bool {
        self.path.is_some() && self.misses < MAX_MISSES
    }

    fn fresh(&self, now: Instant) -> bool {
        self.eligible()
            && self.misses == 0
            && self
                .last_good
                .is_some_and(|at| now.duration_since(at) <= SWITCH_FRESH)
    }
}

struct Group {
    candidates: [Candidate; 2],
    selected: Option<usize>,
    last_switch: Option<Instant>,
    last_traffic: Instant,
}

impl Group {
    fn new(now: Instant) -> Self {
        Self {
            candidates: std::array::from_fn(|_| Candidate::new(now, None)),
            selected: None,
            last_switch: None,
            last_traffic: now,
        }
    }

    fn choose(&mut self, now: Instant, key: &PathKey) -> Decision {
        let [primary, backup] = &self.candidates;
        let previous = self.selected;
        let keep = previous.filter(|i| {
            let c = &self.candidates[*i];
            c.eligible()
                && c.last_good
                    .is_some_and(|at| now.duration_since(at) <= ACTIVE_MAX_AGE)
        });
        let recover = keep == Some(1)
            && primary.fresh(now)
            && primary.successes >= 3
            && primary
                .healthy_since
                .is_some_and(|at| now.duration_since(at) >= RECOVERY)
            && self
                .last_switch
                .is_none_or(|at| now.duration_since(at) >= COOLDOWN);
        self.selected = if recover {
            Some(0)
        } else if keep.is_some() {
            keep
        } else if primary.fresh(now) {
            Some(0)
        } else if (!primary.eligible() || previous.is_some() || self.last_switch.is_some())
            && backup.fresh(now)
        {
            Some(1)
        } else {
            None
        };

        if previous != self.selected {
            self.last_switch = Some(now);
            tracing::info!(?key, from = ?previous, to = ?self.selected, recovery = recover, "relay failover selection changed");
        }
        if let Some(i) = self.selected {
            return Decision::Relay(self.candidates[i].path.unwrap().relay, i);
        }
        if self.candidates.iter().all(|c| !c.eligible()) {
            return Decision::Unavailable;
        }
        Decision::Checking
    }

    fn interval(&self, index: usize, now: Instant) -> Duration {
        if self.selected.is_none() || (self.selected == Some(1) && index == 0) {
            return ACTIVE;
        }
        let active = self.selected.unwrap();
        if self.candidates[active].misses != 0 {
            return FAST;
        }
        if now.duration_since(self.last_traffic) >= IDLE_AFTER {
            return IDLE;
        }
        if index == active { ACTIVE } else { STANDBY }
    }
}

#[derive(Default)]
pub(super) struct RelayFailover {
    groups: Mutex<HashMap<PathKey, Group>>,
    response_window: Mutex<Option<(Instant, u8)>>,
}

impl RelayFailover {
    pub(super) fn select(&self, key: &PathKey, peers: &PeerMap, destination: PeerId, business: bool) -> Decision {
        let now = Instant::now();
        let mut groups = self.groups.lock().unwrap();
        let Some(group) = groups.get_mut(key) else {
            return Decision::Checking;
        };
        if business && now.duration_since(group.last_traffic) >= IDLE_AFTER {
            for candidate in &mut group.candidates {
                candidate.due = candidate.due.min(now);
            }
        }
        if business {
            group.last_traffic = now;
        }
        for candidate in &mut group.candidates {
            if candidate
                .path
                .is_some_and(|p| p.destination != destination || !peers.has_live_peer(p.relay))
            {
                *candidate = Candidate::new(now, None);
            }
        }
        group.choose(now, key)
    }


    pub(super) fn send_failed(&self, key: &PathKey, relay: PeerId) {
        let now = Instant::now();
        if let Some(group) = self.groups.lock().unwrap().get_mut(key) {
            for candidate in &mut group.candidates {
                if candidate.path.is_some_and(|p| p.relay == relay) && candidate.pending.is_none() {
                    candidate.due = candidate.due.min(now);
                }
            }
        }
    }

    fn receive_reply(&self, path: Path, nonce: u64, next_hop_down: bool) {
        let now = Instant::now();
        let mut groups = self.groups.lock().unwrap();
        for (key, group) in groups.iter_mut() {
            for index in 0..2 {
                let candidate = &group.candidates[index];
                if candidate.path != Some(path) {
                    continue;
                }
                let Some(pending) = candidate.pending else {
                    continue;
                };
                if pending.nonce != nonce || now.duration_since(pending.sent) >= TIMEOUT {
                    continue;
                }
                if next_hop_down {
                    let candidate = &mut group.candidates[index];
                    candidate.misses = candidate.misses.max(MAX_MISSES - 1);
                    candidate.miss(now, pending.sent);
                    group.choose(now, key);
                    tracing::debug!(?key, ?path, "relay reported a disconnected destination");
                    return;
                }
                let delay = group.interval(index, now);
                let candidate = &mut group.candidates[index];
                candidate.pending = None;
                candidate.last_good = Some(now);
                candidate.healthy_since.get_or_insert(now);
                candidate.successes = candidate.successes.saturating_add(1);
                candidate.misses = 0;
                let jitter = if delay > FAST {
                    rand::thread_rng().gen_range(90..=110)
                } else {
                    100
                };
                candidate.due = pending.sent + delay * jitter / 100;
                group.choose(now, key);
                tracing::debug!(
                    ?key,
                    ?path,
                    rtt_ms = now.duration_since(pending.sent).as_millis(),
                    "relay path probe acknowledged"
                );
                return;
            }
        }
    }

    fn allow_response(&self, now: Instant) -> bool {
        let mut window = self.response_window.lock().unwrap();
        let (since, count) = window.get_or_insert((now, 0));
        if now.duration_since(*since) >= Duration::from_secs(1) {
            *since = now;
            *count = 0;
        }
        if *count >= 30 {
            return false;
        }
        *count += 1;
        true
    }
}

async fn direct_path(
    peers: &PeerMap,
    source: PeerId,
    relay: Ipv4Addr,
    destination: PeerId,
) -> Option<Path> {
    let relay_id = peers.get_peer_id_by_ipv4(&relay).await?;
    if relay_id == source || relay_id == destination || !peers.has_live_peer(relay_id) {
        return None;
    }
    for id in [relay_id, destination] {
        if !peers
            .get_route_peer_info(id)
            .await?
            .feature_flag?
            .support_relay_failover
        {
            return None;
        }
    }
    Some(Path {
        source,
        relay: relay_id,
        destination,
    })
}

pub(super) async fn run(weak_peers: Weak<PeerMap>) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut config: Option<Arc<Vec<RoutePolicyConfig>>> = None;
    let mut local_ip = None;
    let mut keys = Vec::new();
    let mut known = Vec::new();
    let mut refresh_at = Instant::now();
    loop {
        tick.tick().await;
        let Some(peers) = weak_peers.upgrade() else {
            break;
        };
        let now = Instant::now();
        let policies = peers.global_ctx().get_route_policies();
        let local = peers.global_ctx().get_ipv4().map(|ip| ip.address());
        if config
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &policies))
            || local_ip != local
        {
            keys.clear();
            for (index, policy) in policies.iter().enumerate() {
                if let Some(key) = policy.failover_endpoints()
                    && Some(key[0]) == local
                    && !policies[..index].iter().any(|earlier| {
                        ipv4_matches_pattern(key[0], &earlier.src)
                            && ipv4_matches_pattern(key[1], &earlier.dst)
                    })
                {
                    keys.push(key);
                }
            }
            config = Some(policies);
            local_ip = local;
            refresh_at = now;
        }
        if now >= refresh_at {
            known.clear();
            for key in &keys {
                let mut paths = [None; 2];
                if let Some(dst) = peers.get_peer_id_by_ipv4(&key[1]).await {
                    for index in 0..2 {
                        paths[index] =
                            direct_path(&peers, peers.my_peer_id(), key[index + 2], dst).await;
                    }
                }
                known.push((*key, paths));
            }
            refresh_at = now + FAST;
        }
        if known.is_empty() {
            {
                peers.failover.groups.lock().unwrap().clear();
            }
            drop(peers);
            tokio::time::sleep(FAST - TICK).await;
            continue;
        }

        let probes = {
            let mut groups = peers.failover.groups.lock().unwrap();
            groups.retain(|key, _| keys.contains(key));
            let mut due = Vec::new();
            for (key, paths) in &known {
                let group = groups.entry(*key).or_insert_with(|| Group::new(now));
                for (index, candidate) in group.candidates.iter_mut().enumerate() {
                    let path = paths[index].filter(|p| peers.has_live_peer(p.relay));
                    if candidate.path != path {
                        *candidate = Candidate::new(now, path);
                    }
                    if let Some(pending) = candidate.pending
                        && now.duration_since(pending.sent) >= TIMEOUT
                    {
                        candidate.miss(now, pending.sent);
                    }
                }
                let decision = group.choose(now, key);
                let suspect = group
                    .selected
                    .is_some_and(|i| group.candidates[i].misses > 0);
                for (index, candidate) in group.candidates.iter_mut().enumerate() {
                    let Some(path) = candidate.path else { continue };
                    if candidate.pending.is_some() {
                        continue;
                    }
                    let urgent =
                        decision == Decision::Checking || suspect && group.selected != Some(index);
                    if urgent && candidate.misses == 0 && !candidate.fresh(now) {
                        // Warm up the standby on the first missed active probe.
                        candidate.due = candidate.due.min(now);
                    }
                    if candidate.due <= now {
                        let priority = if urgent || group.selected == Some(index) {
                            0
                        } else {
                            1
                        };
                        due.push((priority, candidate.due, *key, index, path));
                    }
                }
            }

            due.sort_unstable_by_key(|job| (job.0, job.1));
            due.into_iter()
                .take(PROBES_PER_TICK)
                .map(|(_, _, key, index, path)| {
                    let nonce = rand::random();
                    groups.get_mut(&key).unwrap().candidates[index].pending =
                        Some(Pending { nonce, sent: now });
                    (path, nonce)
                })
                .collect::<Vec<_>>()
        };
        for (path, nonce) in probes {
            send_probe(&peers, path.source, path.relay, path, nonce, 0).await;
        }
    }
}

// Every leg is direct and each receiver checks the authenticated adjacent peer.
// Wire format: stage byte, three little-endian peer IDs, and a random nonce.
const PROBE_LEN: usize = 21;

async fn send_probe(peers: &PeerMap, from: PeerId, to: PeerId, path: Path, nonce: u64, stage: u8) {
    let mut payload = [0; PROBE_LEN];
    payload[0] = stage;
    payload[1..5].copy_from_slice(&path.source.to_le_bytes());
    payload[5..9].copy_from_slice(&path.relay.to_le_bytes());
    payload[9..13].copy_from_slice(&path.destination.to_le_bytes());
    payload[13..21].copy_from_slice(&nonce.to_le_bytes());
    let mut packet = ZCPacket::new_with_payload(&payload);
    packet.fill_peer_manager_hdr(from, to, PacketType::RelayPathProbe as u8);
    // Skip when the tunnel queue is full. Health checks must not stall packet reception.
    peers.try_send_probe(packet, to).await;
}

async fn allowed_path(peers: &PeerMap, path: Path) -> bool {
    let am_relay = path.relay == peers.my_peer_id();
    let ctx = peers.global_ctx();
    if am_relay && ctx.flags_arc().disable_relay_data {
        return false;
    }
    let (Some(src), Some(dst), Some(relay)) = (
        peers.get_ipv4_by_peer_id(path.source).await,
        peers.get_ipv4_by_peer_id(path.destination).await,
        peers.get_ipv4_by_peer_id(path.relay).await,
    ) else {
        return false;
    };
    if am_relay {
        let whitelist = ctx.get_relay_peer_whitelist();
        if !whitelist.is_empty()
            && ![src, dst].iter().all(|ip| {
                whitelist
                    .iter()
                    .any(|pattern| ipv4_matches_pattern(*ip, pattern))
            })
        {
            return false;
        }
    }
    ctx.get_route_policies().iter().any(|policy| {
        policy
            .failover_endpoints()
            .is_some_and(|key| key[0] == src && key[1] == dst && key[2..].contains(&relay))
    })
}

pub(super) async fn receive_probe(peers: &PeerMap, packet: &ZCPacket) {
    let payload = packet.payload();
    if payload.len() != PROBE_LEN {
        return;
    }
    let path = Path {
        source: PeerId::from_le_bytes(payload[1..5].try_into().unwrap()),
        relay: PeerId::from_le_bytes(payload[5..9].try_into().unwrap()),
        destination: PeerId::from_le_bytes(payload[9..13].try_into().unwrap()),
    };
    if path.source == path.relay
        || path.source == path.destination
        || path.relay == path.destination
    {
        return;
    }
    let stage = payload[0];
    let (from, to, next) = match stage {
        0 => (path.source, path.relay, Some(path.destination)),
        1 => (path.relay, path.destination, Some(path.relay)),
        2 => (path.destination, path.relay, Some(path.source)),
        3 | 4 => (path.relay, path.source, None),
        _ => return,
    };
    let header = packet.peer_manager_header().unwrap();
    if to != peers.my_peer_id()
        || from != header.from_peer_id.get()
        || to != header.to_peer_id.get()
        || packet.ingress_peer != Some(from)
        || header.forward_counter != 1
    {
        return;
    }
    let nonce = u64::from_le_bytes(payload[13..21].try_into().unwrap());
    if let Some(next) = next {
        if !allowed_path(peers, path).await || !peers.failover.allow_response(Instant::now()) {
            return;
        }
        if peers.has_live_peer(next) {
            send_probe(peers, to, next, path, nonce, stage + 1).await;
        } else if stage == 0 {
            // The relay knows its final hop is gone. Skip the timeout streak.
            send_probe(peers, to, from, path, nonce, 4).await;
        }
    } else {
        peers.failover.receive_reply(path, nonce, stage == 4);
    }
}

pub(super) async fn can_forward_strict(
    peers: &PeerMap,
    packet: &ZCPacket,
    source: PeerId,
    destination: PeerId,
) -> bool {
    packet.ingress_peer == Some(source)
        && peers.has_live_peer(destination)
        && allowed_path(
            peers,
            Path {
                source,
                relay: peers.my_peer_id(),
                destination,
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pro_relay_failover_requires_fresh_backup_and_stable_recovery() {
        let now = Instant::now();
        let key =
            ["10.42.0.1", "10.42.0.4", "10.42.0.2", "10.42.0.3"].map(|ip| ip.parse().unwrap());
        let mut group = Group::new(now);
        for (i, candidate) in group.candidates.iter_mut().enumerate() {
            candidate.path = Some(Path {
                source: 1,
                destination: 4,
                relay: i as u32 + 2,
            });
            candidate.last_good = Some(now);
        }
        assert_eq!(group.choose(now, &key), Decision::Relay(2, 0));
        let failed_at = now + Duration::from_secs(6);
        group.candidates[0].misses = MAX_MISSES;
        assert_eq!(group.choose(failed_at, &key), Decision::Checking);
        group.candidates[1].last_good = Some(failed_at);
        assert_eq!(group.choose(failed_at, &key), Decision::Relay(3, 1));

        let short_recovery = failed_at + RECOVERY;
        let primary = &mut group.candidates[0];
        primary.misses = 0;
        primary.healthy_since = Some(short_recovery - Duration::from_secs(10));
        primary.successes = 3;
        primary.last_good = Some(short_recovery);
        assert_eq!(group.choose(short_recovery, &key), Decision::Relay(3, 1));
        let stable_recovery = failed_at + COOLDOWN;
        group.candidates[0].last_good = Some(stable_recovery);
        group.candidates[1].last_good = Some(stable_recovery);
        assert_eq!(group.choose(stable_recovery, &key), Decision::Relay(2, 0));
        group.candidates[0].path = None;
        group.candidates[1].path = None;
        assert_eq!(group.choose(stable_recovery, &key), Decision::Unavailable);
    }
}
