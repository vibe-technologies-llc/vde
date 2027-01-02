use std::collections::{BTreeMap, VecDeque};

use super::packet::{Kind, MAX_SACK_BYTES, Packet};

pub(crate) const PACKET_PAYLOAD: usize = 1200;
pub(crate) const RECV_WINDOW_BYTES: usize = 256 * 1024;
pub(crate) const SEND_BUFFER_BYTES: usize = 256 * 1024;
pub(crate) const MAX_CWND_BYTES: usize = 256 * 1024;
pub(crate) const MIN_CWND_BYTES: usize = PACKET_PAYLOAD;
pub(crate) const MAX_REORDER_PACKETS: usize = 256;
pub(crate) const TARGET_DELAY_US: i64 = 100_000;
const MAX_CWND_INCREASE_PER_RTT: f64 = 3_000.0;
const INITIAL_RTO_US: u64 = 500_000;
const MIN_RTO_US: u64 = 200_000;
const MAX_RTO_US: u64 = 10_000_000;
const MAX_SYN_TIMEOUTS: u32 = 4;
const MAX_DATA_TIMEOUTS: u32 = 6;
const KEEPALIVE_US: u64 = 29_000_000;
const SILENCE_TIMEOUT_US: u64 = 60_000_000;
const SYN_RECEIVED_TIMEOUT_US: u64 = 10_000_000;
const ZERO_WINDOW_PROBE_US: u64 = 500_000;
const MAX_ZERO_WINDOW_PROBE_US: u64 = 5_000_000;
const BASE_DELAY_BUCKETS: usize = 12;
const BASE_DELAY_BUCKET_US: u64 = 10_000_000;
const MAX_QUEUED_OUTGOING: usize = 256;
const FAST_RETRANSMIT_THRESHOLD: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    SynSent,
    SynReceived,
    Connected,
    FinSent,
    Closed,
    Reset,
}

struct InFlight {
    seq_nr: u16,
    kind: Kind,
    payload: Vec<u8>,
    sent_at_us: u64,
    transmissions: u32,
    acked: bool,
    need_resend: bool,
}

impl InFlight {
    const fn had_a_round_trip(&self, now_us: u64, round_trip_us: u64) -> bool {
        self.transmissions == 1 || now_us.saturating_sub(self.sent_at_us) >= round_trip_us
    }
}

struct BaseDelay {
    buckets: [Option<u32>; BASE_DELAY_BUCKETS],
    current: usize,
    bucket_started_us: u64,
}

impl BaseDelay {
    const fn new(now_us: u64) -> Self {
        Self {
            buckets: [None; BASE_DELAY_BUCKETS],
            current: 0,
            bucket_started_us: now_us,
        }
    }

    fn record(&mut self, sample: u32, now_us: u64) -> i64 {
        let elapsed = now_us.saturating_sub(self.bucket_started_us);

        if elapsed >= BASE_DELAY_BUCKET_US {
            let steps = (elapsed / BASE_DELAY_BUCKET_US).min(BASE_DELAY_BUCKETS as u64) as usize;

            for _ in 0..steps {
                self.current = (self.current + 1) % BASE_DELAY_BUCKETS;
                self.buckets[self.current] = None;
            }

            self.bucket_started_us = now_us;
        }

        self.buckets[self.current] = Some(match self.buckets[self.current] {
            None => sample,
            Some(existing) if wrapping_lt_u32(sample, existing) => sample,
            Some(existing) => existing,
        });

        let mut base = sample;

        for entry in self.buckets.into_iter().flatten() {
            if wrapping_lt_u32(entry, base) {
                base = entry;
            }
        }

        let diff = sample.wrapping_sub(base) as i32;

        i64::from(diff.clamp(0, 5_000_000))
    }
}

pub(crate) struct Connection {
    phase: Phase,
    recv_id: u16,
    send_id: u16,
    seq_nr: u16,
    ack_nr: u16,
    has_ack: bool,
    peer_wnd: usize,
    cwnd: usize,
    in_flight_bytes: usize,
    in_flight: VecDeque<InFlight>,
    send_buf: VecDeque<u8>,
    recv_buf: VecDeque<u8>,
    reorder: BTreeMap<u16, Vec<u8>>,
    reorder_bytes: usize,
    remote_fin_seq: Option<u16>,
    local_fin_wanted: bool,
    local_fin_seq: Option<u16>,
    last_reply_micro: u32,
    base_delay: BaseDelay,
    srtt_us: Option<u64>,
    rttvar_us: u64,
    rto_us: u64,
    consecutive_timeouts: u32,
    retransmit_deadline_us: Option<u64>,
    zero_wnd_probe_at_us: Option<u64>,
    zero_wnd_probe_interval_us: u64,
    last_recv_us: u64,
    last_sent_us: u64,
    dup_ack_count: u32,
    last_cut_us: Option<u64>,
    last_ack_seen: u16,
    advertised_zero_wnd: bool,
    outgoing: VecDeque<Packet>,
}

impl Connection {
    pub(crate) fn initiate(recv_id: u16, initial_seq: u16, now_us: u64) -> Self {
        let send_id = recv_id.wrapping_add(1);
        let mut conn = Self {
            phase: Phase::SynSent,
            recv_id,
            send_id,
            seq_nr: initial_seq.wrapping_add(1),
            ack_nr: 0,
            has_ack: false,
            peer_wnd: PACKET_PAYLOAD * 4,
            cwnd: PACKET_PAYLOAD * 2,
            in_flight_bytes: 0,
            in_flight: VecDeque::new(),
            send_buf: VecDeque::new(),
            recv_buf: VecDeque::new(),
            reorder: BTreeMap::new(),
            reorder_bytes: 0,
            remote_fin_seq: None,
            local_fin_wanted: false,
            local_fin_seq: None,
            last_reply_micro: 0,
            base_delay: BaseDelay::new(now_us),
            srtt_us: None,
            rttvar_us: 0,
            rto_us: INITIAL_RTO_US,
            consecutive_timeouts: 0,
            retransmit_deadline_us: Some(now_us.saturating_add(INITIAL_RTO_US)),
            zero_wnd_probe_at_us: None,
            zero_wnd_probe_interval_us: ZERO_WINDOW_PROBE_US,
            last_recv_us: now_us,
            last_sent_us: now_us,
            dup_ack_count: 0,
            last_cut_us: None,
            last_ack_seen: initial_seq.wrapping_sub(1),
            advertised_zero_wnd: false,
            outgoing: VecDeque::new(),
        };

        let syn = Packet {
            kind: Kind::Syn,
            connection_id: recv_id,
            timestamp_us: now_us as u32,
            timestamp_diff_us: 0,
            wnd_size: conn.advertised_window(),
            seq_nr: initial_seq,
            ack_nr: 0,
            sack: Vec::new(),
            payload: Vec::new(),
        };

        conn.in_flight.push_back(InFlight {
            seq_nr: initial_seq,
            kind: Kind::Syn,
            payload: Vec::new(),
            sent_at_us: now_us,
            transmissions: 1,
            acked: false,
            need_resend: false,
        });
        conn.push_outgoing(syn, now_us);
        conn
    }

    pub(crate) fn accept(syn: &Packet, initial_seq: u16, now_us: u64) -> Self {
        let send_id = syn.connection_id;
        let recv_id = syn.connection_id.wrapping_add(1);
        let reply_micro = (now_us as u32).wrapping_sub(syn.timestamp_us);

        let mut conn = Self {
            phase: Phase::SynReceived,
            recv_id,
            send_id,
            seq_nr: initial_seq,
            ack_nr: syn.seq_nr,
            has_ack: true,
            peer_wnd: (syn.wnd_size as usize).min(MAX_CWND_BYTES),
            cwnd: PACKET_PAYLOAD * 2,
            in_flight_bytes: 0,
            in_flight: VecDeque::new(),
            send_buf: VecDeque::new(),
            recv_buf: VecDeque::new(),
            reorder: BTreeMap::new(),
            reorder_bytes: 0,
            remote_fin_seq: None,
            local_fin_wanted: false,
            local_fin_seq: None,
            last_reply_micro: reply_micro,
            base_delay: BaseDelay::new(now_us),
            srtt_us: None,
            rttvar_us: 0,
            rto_us: INITIAL_RTO_US,
            consecutive_timeouts: 0,
            retransmit_deadline_us: None,
            zero_wnd_probe_at_us: None,
            zero_wnd_probe_interval_us: ZERO_WINDOW_PROBE_US,
            last_recv_us: now_us,
            last_sent_us: now_us,
            dup_ack_count: 0,
            last_cut_us: None,
            last_ack_seen: initial_seq.wrapping_sub(1),
            advertised_zero_wnd: false,
            outgoing: VecDeque::new(),
        };

        conn.send_state(now_us);
        conn
    }

    pub(crate) const fn phase(&self) -> Phase {
        self.phase
    }

    #[cfg(test)]
    pub(crate) const fn cwnd(&self) -> usize {
        self.cwnd
    }

    #[cfg(test)]
    pub(crate) fn buffered_recv_bytes(&self) -> usize {
        self.recv_buf.len() + self.reorder_bytes
    }

    #[cfg(test)]
    pub(crate) fn buffered_send_bytes(&self) -> usize {
        self.send_buf.len() + self.in_flight_bytes
    }

    pub(crate) const fn send_id(&self) -> u16 {
        self.send_id
    }

    pub(crate) fn send_capacity(&self) -> usize {
        if matches!(self.phase, Phase::FinSent | Phase::Closed | Phase::Reset)
            || self.local_fin_wanted
        {
            return 0;
        }

        SEND_BUFFER_BYTES.saturating_sub(self.send_buf.len() + self.in_flight_bytes)
    }

    pub(crate) fn write(&mut self, bytes: &[u8], now_us: u64) -> usize {
        let room = self.send_capacity();
        let take = bytes.len().min(room);

        if take > 0 {
            self.send_buf.extend(&bytes[..take]);
            self.flush_send(now_us);
        }

        take
    }

    pub(crate) fn read(&mut self, dest: &mut [u8], now_us: u64) -> usize {
        let take = dest.len().min(self.recv_buf.len());

        for slot in &mut dest[..take] {
            *slot = self.recv_buf.pop_front().unwrap_or(0);
        }

        if take > 0
            && self.advertised_zero_wnd
            && self.advertised_window() as usize >= PACKET_PAYLOAD
            && !matches!(self.phase, Phase::Closed | Phase::Reset)
        {
            self.send_state(now_us);
        }

        take
    }

    pub(crate) fn has_readable(&self) -> bool {
        !self.recv_buf.is_empty()
    }

    pub(crate) fn is_eof(&self) -> bool {
        self.recv_buf.is_empty()
            && (matches!(self.phase, Phase::Closed | Phase::Reset) || self.remote_fin_complete())
    }

    pub(crate) fn close(&mut self, now_us: u64) {
        if matches!(self.phase, Phase::Closed | Phase::Reset) {
            return;
        }

        self.local_fin_wanted = true;
        self.flush_send(now_us);
    }

    #[cfg(test)]
    pub(crate) fn reset(&mut self, now_us: u64) {
        if matches!(self.phase, Phase::Reset | Phase::Closed) {
            return;
        }

        let pkt = Packet {
            kind: Kind::Reset,
            connection_id: self.send_id,
            timestamp_us: now_us as u32,
            timestamp_diff_us: self.last_reply_micro,
            wnd_size: 0,
            seq_nr: self.seq_nr,
            ack_nr: self.ack_nr,
            sack: Vec::new(),
            payload: Vec::new(),
        };

        self.phase = Phase::Reset;
        self.in_flight.clear();
        self.in_flight_bytes = 0;
        self.send_buf.clear();
        self.retransmit_deadline_us = None;
        self.zero_wnd_probe_at_us = None;
        self.push_outgoing(pkt, now_us);
    }

    pub(crate) fn poll_transmit(&mut self) -> Option<Packet> {
        self.outgoing.pop_front()
    }

    pub(crate) fn next_timeout_us(&self) -> Option<u64> {
        if matches!(self.phase, Phase::Closed | Phase::Reset) {
            return None;
        }

        let mut earliest = self.retransmit_deadline_us;

        let mut consider = |at: u64| {
            earliest = Some(earliest.map_or(at, |prev| prev.min(at)));
        };

        if let Some(probe) = self.zero_wnd_probe_at_us {
            consider(probe);
        }

        if self.phase == Phase::SynReceived {
            consider(self.last_recv_us.saturating_add(SYN_RECEIVED_TIMEOUT_US));
        }

        if matches!(self.phase, Phase::Connected | Phase::FinSent) {
            consider(self.last_sent_us.saturating_add(KEEPALIVE_US));
            consider(self.last_recv_us.saturating_add(SILENCE_TIMEOUT_US));
        }

        earliest
    }

    pub(crate) fn handle_timeout(&mut self, now_us: u64) {
        if matches!(self.phase, Phase::Closed | Phase::Reset) {
            return;
        }

        if self.phase == Phase::SynReceived
            && now_us.saturating_sub(self.last_recv_us) >= SYN_RECEIVED_TIMEOUT_US
        {
            self.phase = Phase::Reset;
            return;
        }

        if matches!(self.phase, Phase::Connected | Phase::FinSent)
            && now_us.saturating_sub(self.last_recv_us) >= SILENCE_TIMEOUT_US
        {
            self.phase = Phase::Reset;
            self.in_flight.clear();
            self.in_flight_bytes = 0;
            self.retransmit_deadline_us = None;
            self.zero_wnd_probe_at_us = None;
            return;
        }

        if let Some(deadline) = self.retransmit_deadline_us
            && now_us >= deadline
        {
            self.consecutive_timeouts += 1;

            let max_timeouts = if self.phase == Phase::SynSent {
                MAX_SYN_TIMEOUTS
            } else {
                MAX_DATA_TIMEOUTS
            };

            if self.consecutive_timeouts > max_timeouts {
                self.phase = Phase::Reset;
                self.in_flight.clear();
                self.in_flight_bytes = 0;
                self.retransmit_deadline_us = None;
                self.zero_wnd_probe_at_us = None;
                return;
            }

            self.rto_us = (self.rto_us.saturating_mul(2)).min(MAX_RTO_US);
            self.cwnd = MIN_CWND_BYTES;

            for entry in &mut self.in_flight {
                if !entry.acked {
                    entry.need_resend = true;
                }
            }

            self.resend_marked(now_us, 1);

            self.retransmit_deadline_us = if self.in_flight.is_empty() {
                None
            } else {
                Some(now_us.saturating_add(self.rto_us))
            };
        }

        if let Some(probe_at) = self.zero_wnd_probe_at_us
            && now_us >= probe_at
        {
            if self.peer_wnd == 0 && !self.send_buf.is_empty() && self.in_flight.is_empty() {
                self.send_state(now_us);
                self.zero_wnd_probe_interval_us =
                    (self.zero_wnd_probe_interval_us.saturating_mul(2))
                        .min(MAX_ZERO_WINDOW_PROBE_US);
                self.zero_wnd_probe_at_us =
                    Some(now_us.saturating_add(self.zero_wnd_probe_interval_us));
            } else {
                self.zero_wnd_probe_at_us = None;
            }
        }

        if matches!(self.phase, Phase::Connected | Phase::FinSent)
            && self.in_flight.is_empty()
            && now_us.saturating_sub(self.last_sent_us) >= KEEPALIVE_US
        {
            self.send_state(now_us);
        }
    }

    pub(crate) fn on_packet(&mut self, packet: &Packet, now_us: u64) {
        if self.phase == Phase::Reset {
            return;
        }

        if self.phase == Phase::Closed {
            if packet.kind == Kind::Fin && packet.connection_id == self.recv_id {
                self.last_reply_micro = (now_us as u32).wrapping_sub(packet.timestamp_us);
                self.send_state(now_us);
            }

            return;
        }

        if packet.kind == Kind::Reset {
            if packet.connection_id == self.recv_id || packet.connection_id == self.send_id {
                self.phase = Phase::Reset;
                self.in_flight.clear();
                self.in_flight_bytes = 0;
                self.send_buf.clear();
                self.retransmit_deadline_us = None;
                self.zero_wnd_probe_at_us = None;
            }

            return;
        }

        if packet.kind == Kind::Syn {
            if packet.connection_id == self.send_id && self.has_ack {
                self.last_recv_us = now_us;
                self.last_reply_micro = (now_us as u32).wrapping_sub(packet.timestamp_us);
                self.send_state(now_us);
            }

            return;
        }

        if packet.connection_id != self.recv_id {
            return;
        }

        self.last_recv_us = now_us;
        self.last_reply_micro = (now_us as u32).wrapping_sub(packet.timestamp_us);
        self.peer_wnd = (packet.wnd_size as usize).min(MAX_CWND_BYTES);

        if self.peer_wnd > 0 {
            self.zero_wnd_probe_at_us = None;
            self.zero_wnd_probe_interval_us = ZERO_WINDOW_PROBE_US;
        }

        if self.phase == Phase::SynSent {
            if packet.kind == Kind::State {
                let syn_seq = self.in_flight.front().map(|entry| entry.seq_nr);

                if syn_seq == Some(packet.ack_nr) {
                    self.ack_nr = packet.seq_nr.wrapping_sub(1);
                    self.has_ack = true;
                    self.phase = Phase::Connected;
                    self.process_ack(packet, now_us);
                    self.flush_send(now_us);
                }
            }

            return;
        }

        if self.phase == Phase::SynReceived {
            self.phase = Phase::Connected;
        }

        self.process_ack(packet, now_us);

        let mut should_ack = false;

        match packet.kind {
            Kind::Data => {
                self.receive_data(packet.seq_nr, &packet.payload);
                should_ack = true;
            }

            Kind::Fin => {
                self.remote_fin_seq = Some(packet.seq_nr);
                self.advance_reorder();
                should_ack = true;
            }

            Kind::State => {
                if self.advertised_window() as usize >= PACKET_PAYLOAD
                    && now_us.saturating_sub(self.last_sent_us) >= ZERO_WINDOW_PROBE_US / 2
                {
                    should_ack = true;
                }
            }

            Kind::Reset | Kind::Syn => {}
        }

        if should_ack {
            self.send_state(now_us);
        }

        self.check_closed();
        self.flush_send(now_us);
    }

    fn process_ack(&mut self, packet: &Packet, now_us: u64) {
        let mut bytes_acked = 0_usize;
        let mut any_newly_acked = false;

        for entry in &mut self.in_flight {
            if !entry.acked && seq_le(entry.seq_nr, packet.ack_nr) {
                entry.acked = true;
                any_newly_acked = true;
                bytes_acked += entry.payload.len();

                if entry.transmissions == 1 {
                    let rtt = now_us.saturating_sub(entry.sent_at_us);

                    update_rtt(
                        &mut self.srtt_us,
                        &mut self.rttvar_us,
                        &mut self.rto_us,
                        rtt,
                    );
                }
            }
        }

        if !packet.sack.is_empty() {
            for (byte_index, &byte) in packet.sack.iter().enumerate() {
                if byte == 0 {
                    continue;
                }

                for bit in 0..8 {
                    if (byte & (1 << bit)) != 0 {
                        let offset = (byte_index * 8 + bit + 2) as u16;
                        let sacked_seq = packet.ack_nr.wrapping_add(offset);

                        for entry in &mut self.in_flight {
                            if entry.seq_nr == sacked_seq && !entry.acked {
                                entry.acked = true;
                                any_newly_acked = true;
                                bytes_acked += entry.payload.len();
                            }
                        }
                    }
                }
            }
        }

        while let Some(front) = self.in_flight.front() {
            if front.acked {
                let removed = self.in_flight.pop_front().expect("front exists");

                self.in_flight_bytes = self.in_flight_bytes.saturating_sub(removed.payload.len());
            } else {
                break;
            }
        }

        if any_newly_acked {
            self.consecutive_timeouts = 0;
            self.dup_ack_count = 0;
            self.last_ack_seen = packet.ack_nr;

            if packet.timestamp_diff_us != 0 && bytes_acked > 0 {
                let queueing_delay = self.base_delay.record(packet.timestamp_diff_us, now_us);

                self.update_ledbat(bytes_acked, queueing_delay);
            }
        } else if !self.in_flight.is_empty()
            && packet.kind == Kind::State
            && packet.ack_nr == self.last_ack_seen
        {
            self.dup_ack_count += 1;
        }

        let round_trip_us = self.srtt_us.unwrap_or(self.rto_us);
        let mut fast_retransmit_triggered = false;
        let mut acked_after = 0_u32;

        for entry in self.in_flight.iter_mut().rev() {
            if entry.acked {
                acked_after += 1;
            } else if acked_after >= FAST_RETRANSMIT_THRESHOLD
                && entry.had_a_round_trip(now_us, round_trip_us)
            {
                entry.need_resend = true;
                fast_retransmit_triggered = true;
            }
        }

        if self.dup_ack_count >= FAST_RETRANSMIT_THRESHOLD
            && let Some(first) = self.in_flight.front_mut()
            && !first.acked
            && first.had_a_round_trip(now_us, round_trip_us)
        {
            first.need_resend = true;
            fast_retransmit_triggered = true;
            self.dup_ack_count = 0;
        }

        if fast_retransmit_triggered {
            if self
                .last_cut_us
                .is_none_or(|cut| now_us.saturating_sub(cut) >= round_trip_us)
            {
                self.cwnd = (self.cwnd / 2).max(MIN_CWND_BYTES);
                self.last_cut_us = Some(now_us);
            }

            self.resend_marked(now_us, 4);
        }

        self.retransmit_deadline_us = self
            .in_flight
            .front()
            .map(|front| front.sent_at_us.saturating_add(self.rto_us));
    }

    fn update_ledbat(&mut self, bytes_acked: usize, queueing_delay_us: i64) {
        let off_target = ((TARGET_DELAY_US - queueing_delay_us) as f64 / TARGET_DELAY_US as f64)
            .clamp(-1.0, 1.0);
        let window_factor = bytes_acked as f64 / self.cwnd.max(PACKET_PAYLOAD) as f64;

        let delta = (MAX_CWND_INCREASE_PER_RTT * off_target * window_factor) as i64;
        let next = (self.cwnd as i64 + delta).clamp(MIN_CWND_BYTES as i64, MAX_CWND_BYTES as i64);

        self.cwnd = next as usize;
    }

    fn receive_data(&mut self, seq_nr: u16, payload: &[u8]) {
        if !self.has_ack {
            return;
        }

        if seq_le(seq_nr, self.ack_nr) {
            return;
        }

        let expected = self.ack_nr.wrapping_add(1);

        if seq_nr == expected {
            if self.recv_buf.len() + payload.len() <= RECV_WINDOW_BYTES {
                self.recv_buf.extend(payload);
                self.ack_nr = seq_nr;
                self.advance_reorder();
            }

            return;
        }

        let distance = seq_nr.wrapping_sub(expected);

        if usize::from(distance) > MAX_REORDER_PACKETS
            || self.reorder.len() >= MAX_REORDER_PACKETS
            || self.recv_buf.len() + self.reorder_bytes + payload.len() > RECV_WINDOW_BYTES
        {
            return;
        }

        if let std::collections::btree_map::Entry::Vacant(slot) = self.reorder.entry(seq_nr) {
            self.reorder_bytes += payload.len();
            slot.insert(payload.to_vec());
        }
    }

    fn advance_reorder(&mut self) {
        loop {
            let expected = self.ack_nr.wrapping_add(1);

            if let Some(bytes) = self.reorder.remove(&expected) {
                self.reorder_bytes = self.reorder_bytes.saturating_sub(bytes.len());
                self.recv_buf.extend(bytes);
                self.ack_nr = expected;
            } else {
                break;
            }
        }

        if let Some(fin_seq) = self.remote_fin_seq
            && self.ack_nr.wrapping_add(1) == fin_seq
        {
            self.ack_nr = fin_seq;
        }
    }

    fn remote_fin_complete(&self) -> bool {
        self.remote_fin_seq
            .is_some_and(|fin_seq| seq_le(fin_seq, self.ack_nr))
    }

    fn check_closed(&mut self) {
        if self.phase == Phase::FinSent && self.in_flight.is_empty() && self.remote_fin_complete() {
            self.phase = Phase::Closed;
            self.retransmit_deadline_us = None;
            self.zero_wnd_probe_at_us = None;
        }
    }

    fn flush_send(&mut self, now_us: u64) {
        if !matches!(self.phase, Phase::Connected | Phase::FinSent) {
            return;
        }

        self.resend_marked(now_us, 4);

        let effective_wnd = self.cwnd.min(self.peer_wnd);

        if self.peer_wnd == 0 && !self.send_buf.is_empty() {
            if self.zero_wnd_probe_at_us.is_none() {
                self.zero_wnd_probe_at_us =
                    Some(now_us.saturating_add(self.zero_wnd_probe_interval_us));
            }

            return;
        }

        while !self.send_buf.is_empty() && self.outgoing.len() < MAX_QUEUED_OUTGOING {
            let allowed = if self.in_flight_bytes == 0 && self.peer_wnd > 0 {
                PACKET_PAYLOAD.min(self.peer_wnd)
            } else {
                effective_wnd.saturating_sub(self.in_flight_bytes)
            };

            if allowed == 0 {
                break;
            }

            let take = self.send_buf.len().min(PACKET_PAYLOAD).min(allowed);
            let mut payload = Vec::with_capacity(take);

            for _ in 0..take {
                payload.push(self.send_buf.pop_front().expect("non-empty"));
            }

            let seq_nr = self.seq_nr;

            self.seq_nr = self.seq_nr.wrapping_add(1);
            self.in_flight_bytes += payload.len();

            let pkt = Packet {
                kind: Kind::Data,
                connection_id: self.send_id,
                timestamp_us: now_us as u32,
                timestamp_diff_us: self.last_reply_micro,
                wnd_size: self.advertised_window(),
                seq_nr,
                ack_nr: self.ack_nr,
                sack: self.build_sack(),
                payload: payload.clone(),
            };

            self.in_flight.push_back(InFlight {
                seq_nr,
                kind: Kind::Data,
                payload,
                sent_at_us: now_us,
                transmissions: 1,
                acked: false,
                need_resend: false,
            });
            self.push_outgoing(pkt, now_us);

            if self.retransmit_deadline_us.is_none() {
                self.retransmit_deadline_us = Some(now_us.saturating_add(self.rto_us));
            }
        }

        if self.local_fin_wanted
            && self.local_fin_seq.is_none()
            && self.send_buf.is_empty()
            && self.outgoing.len() < MAX_QUEUED_OUTGOING
        {
            let seq_nr = self.seq_nr;

            self.seq_nr = self.seq_nr.wrapping_add(1);
            self.local_fin_seq = Some(seq_nr);
            self.phase = Phase::FinSent;

            let fin = Packet {
                kind: Kind::Fin,
                connection_id: self.send_id,
                timestamp_us: now_us as u32,
                timestamp_diff_us: self.last_reply_micro,
                wnd_size: self.advertised_window(),
                seq_nr,
                ack_nr: self.ack_nr,
                sack: self.build_sack(),
                payload: Vec::new(),
            };

            self.in_flight.push_back(InFlight {
                seq_nr,
                kind: Kind::Fin,
                payload: Vec::new(),
                sent_at_us: now_us,
                transmissions: 1,
                acked: false,
                need_resend: false,
            });
            self.push_outgoing(fin, now_us);

            if self.retransmit_deadline_us.is_none() {
                self.retransmit_deadline_us = Some(now_us.saturating_add(self.rto_us));
            }
        }
    }

    fn resend_marked(&mut self, now_us: u64, limit: usize) {
        let mut sent = 0;
        let wnd_size = self.advertised_window();
        let sack = self.build_sack();
        let reply_micro = self.last_reply_micro;
        let ack_nr = self.ack_nr;
        let mut to_send = Vec::new();

        for entry in &mut self.in_flight {
            if sent >= limit {
                break;
            }

            if !entry.acked && entry.need_resend {
                entry.need_resend = false;
                entry.sent_at_us = now_us;
                entry.transmissions += 1;

                let connection_id = if entry.kind == Kind::Syn {
                    self.recv_id
                } else {
                    self.send_id
                };

                to_send.push(Packet {
                    kind: entry.kind,
                    connection_id,
                    timestamp_us: now_us as u32,
                    timestamp_diff_us: reply_micro,
                    wnd_size,
                    seq_nr: entry.seq_nr,
                    ack_nr: if entry.kind == Kind::Syn { 0 } else { ack_nr },
                    sack: if entry.kind == Kind::Syn {
                        Vec::new()
                    } else {
                        sack.clone()
                    },
                    payload: entry.payload.clone(),
                });
                sent += 1;
            }
        }

        for pkt in to_send {
            self.push_outgoing(pkt, now_us);
        }
    }

    fn send_state(&mut self, now_us: u64) {
        let wnd_size = self.advertised_window();

        self.advertised_zero_wnd = (wnd_size as usize) < PACKET_PAYLOAD;

        let pkt = Packet {
            kind: Kind::State,
            connection_id: self.send_id,
            timestamp_us: now_us as u32,
            timestamp_diff_us: self.last_reply_micro,
            wnd_size,
            seq_nr: self.seq_nr,
            ack_nr: self.ack_nr,
            sack: self.build_sack(),
            payload: Vec::new(),
        };

        self.push_outgoing(pkt, now_us);
    }

    fn push_outgoing(&mut self, pkt: Packet, now_us: u64) {
        if self.outgoing.len() < MAX_QUEUED_OUTGOING {
            self.outgoing.push_back(pkt);
            self.last_sent_us = now_us;
        }
    }

    fn advertised_window(&self) -> u32 {
        RECV_WINDOW_BYTES.saturating_sub(self.recv_buf.len() + self.reorder_bytes) as u32
    }

    fn build_sack(&self) -> Vec<u8> {
        if self.reorder.is_empty() {
            return Vec::new();
        }

        let max_bits = MAX_SACK_BYTES * 8;
        let mut highest_bit = None;
        let mut bits = [0_u8; MAX_SACK_BYTES];

        for &seq in self.reorder.keys() {
            let offset = seq.wrapping_sub(self.ack_nr);

            if offset >= 2 {
                let bit = usize::from(offset - 2);

                if bit < max_bits {
                    bits[bit / 8] |= 1 << (bit % 8);
                    highest_bit = Some(highest_bit.map_or(bit, |prev: usize| prev.max(bit)));
                }
            }
        }

        let Some(highest) = highest_bit else {
            return Vec::new();
        };
        let bytes_needed = ((highest / 8) + 1).next_multiple_of(4).min(MAX_SACK_BYTES);

        bits[..bytes_needed].to_vec()
    }
}

fn update_rtt(srtt_us: &mut Option<u64>, rttvar_us: &mut u64, rto_us: &mut u64, sample_us: u64) {
    let sample = sample_us.clamp(1_000, MAX_RTO_US);

    match *srtt_us {
        None => {
            *srtt_us = Some(sample);
            *rttvar_us = sample / 2;
        }

        Some(srtt) => {
            let delta = srtt.abs_diff(sample);

            *rttvar_us = (*rttvar_us * 3 + delta) / 4;
            *srtt_us = Some((srtt * 7 + sample) / 8);
        }
    }

    let srtt = srtt_us.unwrap_or(sample);

    *rto_us = (srtt + (*rttvar_us * 4).max(50_000)).clamp(MIN_RTO_US, MAX_RTO_US);
}

const fn seq_le(a: u16, b: u16) -> bool {
    (b.wrapping_sub(a) as i16) >= 0
}

const fn wrapping_lt_u32(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}
