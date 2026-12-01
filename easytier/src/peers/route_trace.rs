use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tokio::sync::oneshot;

use crate::{
    common::{PeerId, error::Error},
    tunnel::packet_def::{PacketType, ZCPacket},
};

// Eight links are the upper limit of the normal peer forwarding loop.
pub(super) const MAX_NODES: usize = 9;
const PREFIX: usize = 15;
const LEN: usize = PREFIX + 4 * MAX_NODES;
pub(super) const TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Selection {
    Default,
    Preferred,
    BestQuality,
    Primary,
    Backup,
    Fallback,
}

impl Selection {
    fn decode(byte: u8) -> Option<Self> {
        [Self::Default, Self::Preferred, Self::BestQuality, Self::Primary, Self::Backup, Self::Fallback]
            .get(usize::from(byte)).copied()
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Preferred => "preferred",
            Self::BestQuality => "best_quality",
            Self::Primary => "primary",
            Self::Backup => "backup",
            Self::Fallback => "fallback",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Outcome {
    Pending,
    Reached,
    Forbidden,
    Unavailable,
    Unsupported,
    HopLimit,
    ForeignNetwork,
}

impl Outcome {
    fn decode(byte: u8) -> Option<Self> {
        [Self::Pending, Self::Reached, Self::Forbidden, Self::Unavailable, Self::Unsupported, Self::HopLimit, Self::ForeignNetwork]
            .get(usize::from(byte)).copied()
    }

    pub(super) fn message(self, detail: PeerId) -> String {
        match self {
            Self::Reached => String::new(),
            Self::Forbidden => "Relay data is blocked by the relay configuration".into(),
            Self::Unavailable => "No eligible forwarding path at the last confirmed node".into(),
            Self::Unsupported => format!("Next peer {detail} does not support route trace"),
            Self::HopLimit => "Trace reached the forwarding hop limit".into(),
            Self::ForeignNetwork => Error::RouteTraceForeignNetwork.to_string(),
            Self::Pending => "No trace reply received before timeout".into(),
        }
    }
}

#[derive(Debug)]
pub(super) struct Trace {
    nonce: u64,
    pub(super) selection: Selection,
    pub(super) outcome: Outcome,
    pub(super) detail: PeerId,
    pub(super) hops: Vec<PeerId>,
}

impl Trace {
    pub(super) fn new(source: PeerId) -> Self {
        Self {
            nonce: rand::random(),
            selection: Selection::Default,
            outcome: Outcome::Pending,
            detail: 0,
            hops: vec![source],
        }
    }

    // Fixed-size payload: nonce, selection, outcome, count, detail, and peer IDs.
    pub(super) fn decode(packet: &ZCPacket) -> Option<Self> {
        let payload = packet.payload();
        if payload.len() != LEN {
            return None;
        }
        let count = usize::from(payload[10]);
        if !(1..=MAX_NODES).contains(&count) {
            return None;
        }
        let hops = payload[PREFIX..PREFIX + 4 * count]
            .chunks_exact(4)
            .map(|id| PeerId::from_le_bytes(id.try_into().unwrap()))
            .collect::<Vec<_>>();
        if hops.iter().enumerate().any(|(i, id)| hops[..i].contains(id)) {
            return None;
        }
        Some(Self {
            nonce: u64::from_le_bytes(payload[..8].try_into().unwrap()),
            selection: Selection::decode(payload[8])?,
            outcome: Outcome::decode(payload[9])?,
            detail: PeerId::from_le_bytes(payload[11..15].try_into().unwrap()),
            hops,
        })
    }

    pub(super) fn write(&self, payload: &mut [u8]) {
        payload[..8].copy_from_slice(&self.nonce.to_le_bytes());
        payload[8] = self.selection as u8;
        payload[9] = self.outcome as u8;
        payload[10] = self.hops.len() as u8;
        payload[11..15].copy_from_slice(&self.detail.to_le_bytes());
        for (id, slot) in self.hops.iter().zip(payload[PREFIX..].chunks_exact_mut(4)) {
            slot.copy_from_slice(&id.to_le_bytes());
        }
    }

    pub(super) fn packet(&self, from: PeerId, to: PeerId, kind: PacketType) -> ZCPacket {
        let mut payload = [0; LEN];
        self.write(&mut payload);
        let mut packet = ZCPacket::new_with_payload(&payload);
        packet.fill_peer_manager_hdr(from, to, kind as u8);
        packet
    }
}

pub(super) fn is_request(packet: &ZCPacket) -> bool {
    packet.peer_manager_header().is_some_and(|hdr| hdr.packet_type == PacketType::RouteTrace as u8)
}

pub(super) fn set_selection(packet: &mut ZCPacket, selection: Selection) {
    if let Some(field) = packet.mut_payload().get_mut(8) {
        *field = selection as u8;
    }
}

struct Pending {
    nonce: u64,
    destination: PeerId,
    reply: oneshot::Sender<Trace>,
}

#[derive(Default)]
pub(super) struct TraceState {
    pending: Mutex<Option<Pending>>,
    responses: Mutex<Option<(Instant, u8)>>,
}

impl TraceState {
    pub(super) fn begin(&self, trace: &Trace, destination: PeerId) -> Result<oneshot::Receiver<Trace>, Error> {
        let mut pending = self.pending.lock().unwrap();
        if pending.as_ref().is_some_and(|p| !p.reply.is_closed()) {
            return Err(Error::RouteError(Some("A route trace is already running on this instance".into())));
        }
        let (reply, receiver) = oneshot::channel();
        *pending = Some(Pending { nonce: trace.nonce, destination, reply });
        Ok(receiver)
    }

    pub(super) fn accept_reply(&self, packet: &ZCPacket, local_peer: PeerId) {
        let Some(trace) = Trace::decode(packet) else { return };
        let Some(header) = packet.peer_manager_header() else { return };
        let reporter = header.from_peer_id.get();
        tracing::debug!(local_peer, reporter, outcome = ?trace.outcome, hops = ?trace.hops, "route trace reply received");
        if trace.hops.first().copied() != Some(local_peer)
            || trace.hops.last().copied() != Some(reporter)
            || trace.outcome == Outcome::Pending
        {
            return;
        }
        let mut pending = self.pending.lock().unwrap();
        if pending.as_ref().is_some_and(|p| {
            p.nonce == trace.nonce && (trace.outcome != Outcome::Reached || p.destination == reporter)
        }) {
            let _ = pending.take().unwrap().reply.send(trace);
        }
    }

    pub(super) fn allow_request(&self, now: Instant) -> bool {
        let mut responses = self.responses.lock().unwrap();
        let (start, count) = responses.get_or_insert((now, 0));
        if now.duration_since(*start) >= Duration::from_secs(1) {
            *start = now;
            *count = 0;
        }
        if *count >= 20 {
            return false;
        }
        *count += 1;
        true
    }
}
