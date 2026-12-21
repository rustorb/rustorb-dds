//! Reliable writers and readers (DDSI-RTPS 2.5, 8.4.2, 8.4.9.2 and
//! 8.4.12.2), without I/O.
//!
//! [`ReliableWriter`] keeps a history of changes and, for each matched
//! reader, what was sent, acknowledged and asked for again. It pushes new
//! changes, answers ACKNACKs with DATA or GAP, and sends HEARTBEATs while
//! changes are not acknowledged. [`ReliableReader`] keeps, for each
//! matched writer, which sequence numbers it has; it delivers changes in
//! order and answers HEARTBEATs with ACKNACKs.
//!
//! Both follow the stateful reference implementation in what they send,
//! but are written against the requirements of 8.4.2 only. They are used
//! by SEDP (rustorb-dds#6) and by the user endpoints of rustorb-dds
//! (rustorb-dds#16).
//!
//! A [`ReliableWriter`] can also serve best-effort readers (8.4.4: a
//! RELIABLE writer matches BEST_EFFORT readers too): they are sent each
//! change once, and no HEARTBEAT, GAP or repair.
//!
//! Changes too large for a datagram go as DATA_FRAG (8.4.14.1, see
//! [`crate::frag`]): the writer resends the fragments a NACK_FRAG asks
//! for, and the reader asks with NACK_FRAG for the fragments it misses
//! of a change it has part of.
//!
//! The caller passes in received submessages and the time, calls `poll`
//! to get the datagrams to send, and waits until `next_deadline`.

use crate::fasthash::FastMap;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::frag::{
    self, FragmentProtection, Fragmentation, Keep, MESSAGE_OVERHEAD, Reassembler, ReassemblyLimits,
};
use crate::message::{Header, Message};
use crate::parameter::ParameterList;
use crate::submessage::{
    AckNack, Data, DataFrag, Gap, Heartbeat, HeartbeatFrag, InfoDestination, InfoTimestamp,
    NackFrag, SerializedPayload, Submessage,
};
use crate::types::{
    Count, EntityId, FragmentNumber, FragmentNumberSet, Guid, GuidPrefix, Locator, SequenceNumber,
    SequenceNumberSet, Time, VendorId,
};
use crate::wire::Endianness;

/// A datagram to send to some locators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// The encoded RTPS message.
    pub bytes: Vec<u8>,
    /// Where to send it: every locator in the list.
    pub locators: Vec<Locator>,
}

/// A change in a writer's history: what a DATA submessage carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The writer that made the change.
    pub writer: Guid,
    /// Its sequence number.
    pub sequence_number: SequenceNumber,
    /// In-line QoS, such as `PID_KEY_HASH` and `PID_STATUS_INFO`.
    pub inline_qos: Option<ParameterList>,
    /// The serialized value or key.
    pub payload: Option<SerializedPayload>,
    /// The source timestamp (INFO_TS), when received.
    pub timestamp: Option<Time>,
}

/// Where to send to a remote endpoint: its unicast locators, or its
/// multicast ones if it has no unicast locator.
fn destination(unicast: &[Locator], multicast: &[Locator]) -> Vec<Locator> {
    if unicast.is_empty() {
        multicast.to_vec()
    } else {
        unicast.to_vec()
    }
}

/// Puts submessages for one destination into messages of at most
/// `max_size` octets (a single submessage larger than that still goes,
/// alone). Each message starts with INFO_DST.
struct Batcher {
    header: Header,
    dest: GuidPrefix,
    max_size: usize,
    /// The messages, each with its approximate size.
    messages: Vec<(Message, usize)>,
    size: usize,
    /// The source timestamp in force in the last message (8.3.4: INFO_TS
    /// applies to the submessages after it in the same message).
    timestamp: Option<Time>,
}

impl Batcher {
    fn new(header: Header, dest: GuidPrefix, max_size: usize) -> Self {
        Batcher {
            header,
            dest,
            max_size,
            messages: Vec::new(),
            size: 0,
            timestamp: None,
        }
    }

    /// Pushes a change: a DATA, or DATA_FRAGs when it is too large
    /// (only the fragments in `fragments`, when given).
    fn push_change(
        &mut self,
        reader_id: EntityId,
        c: &Change,
        frag: &Fragmentation,
        fragments: Option<&BTreeSet<u32>>,
        protection: Option<&dyn FragmentProtection>,
    ) {
        if !frag.needed(c) {
            self.push_timestamped(c.timestamp, data(reader_id, c), frag::data_len(c));
            return;
        }
        let plain;
        let (c, overhead) = match protection.zip(c.payload.as_ref()) {
            Some((pr, p)) => match pr.unprotect(&p.bytes) {
                Some(bytes) => {
                    plain = Change {
                        payload: Some(SerializedPayload {
                            kind: p.kind,
                            bytes,
                        }),
                        ..c.clone()
                    };
                    (&plain, pr.overhead())
                }
                None => (c, 0),
            },
            None => (c, 0),
        };
        for mut d in frag.data_frags(reader_id, c, fragments, self.max_size, overhead) {
            if overhead > 0
                && let Some(pr) = protection
            {
                d.serialized_payload = pr.protect(&d.serialized_payload).into();
            }
            let size = 36
                + frag::inline_qos_len(d.inline_qos.as_ref())
                + d.serialized_payload.len().next_multiple_of(4);
            self.push_timestamped(c.timestamp, Submessage::DataFrag(d), size);
        }
    }

    /// Pushes a DATA or DATA_FRAG, preceded by an INFO_TS when its
    /// timestamp differs from the one in force.
    fn push_timestamped(&mut self, timestamp: Option<Time>, sub: Submessage, size: usize) {
        self.start_if_full(size + 12);
        if self.timestamp != timestamp {
            self.timestamp = timestamp;
            self.push_unchecked(Submessage::InfoTimestamp(InfoTimestamp { timestamp }), 12);
        }
        self.push_unchecked(sub, size);
    }

    fn push(&mut self, sub: Submessage, approx_size: usize) {
        self.start_if_full(approx_size);
        self.push_unchecked(sub, approx_size);
    }

    /// Pushes a small submessage that closes what was pushed before it
    /// (a HEARTBEAT): into the last message while that stays within
    /// `limit`, the largest message the transport carries, even past
    /// `max_size`. A HEARTBEAT in a message of its own made a second
    /// datagram for each sample of about `max_size` (#112).
    fn push_trailer(&mut self, sub: Submessage, approx_size: usize, limit: usize) {
        if self.messages.is_empty() || self.size + approx_size > limit.max(self.max_size) {
            self.start_if_full(usize::MAX);
        }
        self.push_unchecked(sub, approx_size);
    }

    fn start_if_full(&mut self, approx_size: usize) {
        if self.messages.is_empty() || self.size + approx_size > self.max_size {
            let mut m = Message::new(self.header);
            // INFO_DST, INFO_TS, DATA and HEARTBEAT, for a small sample.
            m.submessages.reserve_exact(4);
            m.submessages
                .push(Submessage::InfoDestination(InfoDestination {
                    guid_prefix: self.dest,
                }));
            self.size = MESSAGE_OVERHEAD - 12;
            self.messages.push((m, self.size));
            self.timestamp = None;
        }
    }

    fn push_unchecked(&mut self, sub: Submessage, approx_size: usize) {
        self.size += approx_size;
        let (m, size) = self.messages.last_mut().expect("pushed above");
        *size = self.size;
        m.submessages.push(sub);
    }

    /// Like [`Self::finish`], for the destination of a reader with these
    /// locators: nothing is made when there is nothing to send.
    fn finish_to(self, unicast: &[Locator], multicast: &[Locator], out: &mut Vec<Outgoing>) {
        if !self.messages.is_empty() {
            self.finish(destination(unicast, multicast), out);
        }
    }

    /// Encodes the messages for `locators`: the last one takes the
    /// vector, the others a copy.
    fn finish(self, locators: Vec<Locator>, out: &mut Vec<Outgoing>) {
        let n = self.messages.len();
        let mut locators = Some(locators);
        for (i, (m, size)) in self.messages.into_iter().enumerate() {
            // Made at its full size at once: grown by doubling, a large
            // message was copied a few times into freshly mapped pages,
            // which made the writer of a 256 KiB sample half as fast (#141).
            // A buffer of a message sent before, when there is one
            // ([`crate::pool::messages`], #150).
            let mut bytes = crate::pool::messages().take(size + 64);
            m.encode_into(&mut bytes, Endianness::NATIVE)
                .expect("messages built here are encodable");
            let locators = if i + 1 == n {
                locators.take().unwrap_or_default()
            } else {
                locators.clone().unwrap_or_default()
            };
            out.push(Outgoing { bytes, locators });
        }
    }
}

/// GAP submessages saying that the sequence numbers in `sns` (sorted) are
/// not available: one GAP per run of consecutive numbers.
fn gaps(reader_id: EntityId, writer_id: EntityId, sns: &[SequenceNumber]) -> Vec<Submessage> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < sns.len() {
        let start = sns[i];
        let mut end = start;
        while i + 1 < sns.len() && sns[i + 1].0 == end.0 + 1 {
            i += 1;
            end = sns[i];
        }
        out.push(gap(reader_id, writer_id, start, end));
        i += 1;
    }
    out
}

/// A GAP for `start ..= end`: `gapStart = start`, `gapList.base = end + 1`
/// and an empty bitmap (8.3.8.5).
fn gap(
    reader_id: EntityId,
    writer_id: EntityId,
    start: SequenceNumber,
    end: SequenceNumber,
) -> Submessage {
    Submessage::Gap(Gap {
        reader_id,
        writer_id,
        gap_start: start,
        gap_list: SequenceNumberSet::new(SequenceNumber(end.0 + 1), 0)
            .expect("end + 1 is at least 1"),
        group_info: None,
        filtered_count: None,
    })
}

/// Timing of a [`ReliableWriter`] (8.4.7.1). All of them can be tuned, as
/// 8.4.2.1 requires.
#[derive(Clone, Debug)]
pub struct WriterConfig {
    /// How often to send a HEARTBEAT to readers that have not acknowledged
    /// everything.
    pub heartbeat_period: Duration,
    /// How long to wait after an ACKNACK before sending what it asks for.
    pub nack_response_delay: Duration,
    /// The largest message to build, in octets (default 48 KiB). A
    /// change too large for it still goes alone in a message, unless it
    /// has to be fragmented.
    ///
    /// Each datagram has a cost of its own on the way through the
    /// system, whatever its size: a 256 KiB sample makes its round trip
    /// in about half the time in 48 KiB messages as in 16 KiB ones on
    /// Linux (#112). A change of up to 64 KiB already goes in one
    /// datagram as DATA.
    pub max_message_size: usize,
    /// When and how to send a change as DATA_FRAG.
    pub fragmentation: Fragmentation,
    /// How many changes a reader may have not acknowledged before the
    /// HEARTBEAT sent with the next change asks it to answer (final flag
    /// not set). 1, the default, asks with every change; more saves an
    /// ACKNACK for each change, as for a stream of samples.
    pub acknowledgment_batch: u64,
    /// With `acknowledgment_batch` above 1: how long after the last
    /// change sent a HEARTBEAT asks the readers that have not
    /// acknowledged it to answer.
    pub acknowledgment_delay: Duration,
    /// The most payload, in octets, sent again at once (at least one
    /// change or run of fragments); the rest of what the readers asked
    /// for follows `repair_interval` later, and so on. A reader whose
    /// socket buffer is smaller than a burst of repairs otherwise loses
    /// the same part of each burst and never catches up.
    pub max_repair_size: usize,
    /// How long after `max_repair_size` octets of repairs to send more.
    pub repair_interval: Duration,
}

fn payload_octets(p: Option<&SerializedPayload>) -> usize {
    p.map_or(0, |p| p.bytes.len())
}

/// With [`WriterConfig::acknowledgment_batch`] above 1, a HEARTBEAT also
/// asks a reader to answer once this many payload octets were sent to it
/// since it was last asked, however few the changes: a batch of large
/// samples is not left unacknowledged long.
pub const ASK_OCTETS: usize = 1024 * 1024;

/// The default [`WriterConfig::max_repair_size`]: well below the
/// smallest default UDP receive buffer seen in a DDS implementation
/// (Linux's 208 KiB, which RustDDS keeps).
pub const DEFAULT_MAX_REPAIR_SIZE: usize = 64 * 1024;

impl Default for WriterConfig {
    fn default() -> Self {
        WriterConfig {
            heartbeat_period: Duration::from_secs(1),
            nack_response_delay: Duration::ZERO,
            max_message_size: 48 * 1024,
            fragmentation: Fragmentation::default(),
            acknowledgment_batch: 1,
            acknowledgment_delay: Duration::ZERO,
            max_repair_size: DEFAULT_MAX_REPAIR_SIZE,
            repair_interval: Duration::from_millis(1),
        }
    }
}

/// How a matched reader is served by a [`ReliableWriter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchedReader {
    /// The reader's unicast locators.
    pub unicast: Vec<Locator>,
    /// Its multicast locators, used when it has no unicast one.
    pub multicast: Vec<Locator>,
    /// RELIABLE: the reader gets HEARTBEATs, GAPs and repairs. A
    /// BEST_EFFORT reader is only sent each change once.
    pub reliable: bool,
    /// Whether the reader gets the changes already in the history when it
    /// is matched (TRANSIENT_LOCAL). Otherwise (VOLATILE) it gets only
    /// the changes added after, and is told that the earlier ones are not
    /// relevant to it.
    pub history: bool,
}

#[derive(Debug)]
struct ReaderProxy {
    unicast: Vec<Locator>,
    multicast: Vec<Locator>,
    reliable: bool,
    /// The first sequence number relevant to this reader: those before
    /// were written before it was matched by a VOLATILE writer.
    start: SequenceNumber,
    /// Every sequence number up to this one has been sent (as DATA or GAP).
    highest_sent: SequenceNumber,
    /// Every sequence number up to this one has been acknowledged.
    acked: SequenceNumber,
    /// Sequence numbers the reader asked for again.
    requested: BTreeSet<SequenceNumber>,
    /// Fragments the reader asked for again, by sequence number.
    requested_fragments: BTreeMap<SequenceNumber, BTreeSet<u32>>,
    last_nackfrag: Option<Count>,
    repair_at: Option<Instant>,
    last_acknack: Option<Count>,
    /// The reader asked for a HEARTBEAT (ACKNACK without the final flag).
    heartbeat_due: bool,
    /// The last change of the HEARTBEAT that last asked this reader to
    /// answer: the next asks once `acknowledgment_batch` more changes
    /// are not acknowledged, not with each change while the reader takes
    /// its time to answer.
    asked: SequenceNumber,
    /// The payload octets of the changes sent since a HEARTBEAT last
    /// asked this reader to answer (see [`ASK_OCTETS`]).
    unasked_octets: usize,
    /// The HEARTBEATs to this reader give the start of its range as the
    /// first sequence number (see [`ReliableWriter::steady_heartbeat_first`]).
    steady_first: bool,
    /// How the DATA_FRAGs to this reader are protected, when on their own
    /// (see [`ReliableWriter::protect_fragments`]).
    protection: Option<Arc<dyn FragmentProtection>>,
}

impl ReaderProxy {
    /// The first sequence number of a HEARTBEAT to this reader, when
    /// `first` is the first change kept.
    fn heartbeat_first(&self, first: SequenceNumber) -> SequenceNumber {
        if self.steady_first {
            self.start
        } else {
            first.max(self.start)
        }
    }
}

/// A reliable writer: the history and the reader proxies of a stateful
/// writer (8.4.7, 8.4.9.2).
#[derive(Debug)]
pub struct ReliableWriter {
    guid: Guid,
    vendor_id: VendorId,
    config: WriterConfig,
    history: BTreeMap<SequenceNumber, Change>,
    /// The payload octets of the changes in `history`.
    history_octets: usize,
    last_sn: SequenceNumber,
    readers: FastMap<Guid, ReaderProxy>,
    /// Scratch for the GUIDs of `readers` in order (see [`Self::poll`]).
    order: Vec<Guid>,
    /// The changes directed to one reader: the others are sent a GAP
    /// instead (as for a filtered change, 8.7.3.4).
    directed: BTreeMap<SequenceNumber, Guid>,
    heartbeat_count: i32,
    next_heartbeat: Option<Instant>,
    /// When to ask the readers to acknowledge what was sent without
    /// asking (`acknowledgment_delay`).
    ask_at: Option<Instant>,
    /// Ask at the next poll ([`Self::request_acknowledgment`]).
    ask_now: bool,
}

impl ReliableWriter {
    /// A writer with an empty history and no matched readers.
    pub fn new(guid: Guid, vendor_id: VendorId, config: WriterConfig) -> Self {
        ReliableWriter {
            guid,
            vendor_id,
            config,
            history: BTreeMap::new(),
            history_octets: 0,
            last_sn: SequenceNumber(0),
            readers: FastMap::default(),
            order: Vec::new(),
            directed: BTreeMap::new(),
            heartbeat_count: 0,
            next_heartbeat: None,
            ask_at: None,
            ask_now: false,
        }
    }

    /// Makes the next [`Self::poll`] ask every reader that has not
    /// acknowledged everything to answer, as for a write that waits for
    /// acknowledgments.
    pub fn request_acknowledgment(&mut self) {
        self.ask_now = true;
    }

    /// The writer's GUID.
    pub fn guid(&self) -> Guid {
        self.guid
    }

    /// Adds a change to the history and returns its sequence number. It
    /// is sent to every matched reader at the next [`Self::poll`].
    pub fn add_change(
        &mut self,
        inline_qos: Option<ParameterList>,
        payload: Option<SerializedPayload>,
    ) -> SequenceNumber {
        self.add_change_at(inline_qos, payload, None)
    }

    /// Like [`Self::add_change`], with a source timestamp that is sent in
    /// an INFO_TS before the DATA.
    pub fn add_change_at(
        &mut self,
        inline_qos: Option<ParameterList>,
        payload: Option<SerializedPayload>,
        timestamp: Option<Time>,
    ) -> SequenceNumber {
        self.last_sn.0 += 1;
        let sn = self.last_sn;
        self.history_octets += payload_octets(payload.as_ref());
        self.history.insert(
            sn,
            Change {
                writer: self.guid,
                sequence_number: sn,
                inline_qos,
                payload,
                timestamp,
            },
        );
        sn
    }

    /// Directs the change `sn` to the reader `reader` only: the other
    /// readers are sent a GAP for it.
    pub fn direct(&mut self, sn: SequenceNumber, reader: Guid) {
        if self.history.contains_key(&sn) {
            self.directed.insert(sn, reader);
        }
    }

    /// Whether the change `sn` is for the reader `reader`: it is not
    /// directed to another one.
    pub fn is_for(&self, sn: SequenceNumber, reader: &Guid) -> bool {
        self.directed.get(&sn).is_none_or(|r| r == reader)
    }

    /// Forgets the directions of the changes no longer in the history.
    fn prune_directed(&mut self) {
        match self.history.keys().next() {
            Some(first) => {
                self.directed = self.directed.split_off(first);
                let history = &self.history;
                self.directed.retain(|sn, _| history.contains_key(sn));
            }
            None => self.directed.clear(),
        }
    }

    /// The sequence number of the last change added (0 if none).
    pub fn last_sn(&self) -> SequenceNumber {
        self.last_sn
    }

    /// The number of changes in the history.
    pub fn len(&self) -> usize {
        self.history.len()
    }

    /// Whether the history is empty.
    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    /// Removes the oldest change; returns its sequence number.
    pub fn remove_oldest(&mut self) -> Option<SequenceNumber> {
        let (sn, c) = self.history.pop_first()?;
        self.history_octets -= payload_octets(c.payload.as_ref());
        self.directed.remove(&sn);
        Some(sn)
    }

    /// Removes the changes that every matched reader has acknowledged
    /// (or, for a best-effort reader, was sent), which a VOLATILE writer
    /// no longer needs (8.4.2.3.4). Returns how many were removed.
    pub fn remove_acknowledged(&mut self) -> usize {
        let acked = self
            .readers
            .values()
            .map(|r| r.acked)
            .min()
            .unwrap_or(self.last_sn);
        // One at a time from the front rather than `split_off`, which
        // allocates new nodes on every write (#173).
        let mut removed = 0;
        while self
            .history
            .first_key_value()
            .is_some_and(|(sn, _)| *sn <= acked)
        {
            if let Some((_, c)) = self.history.pop_first() {
                self.history_octets -= payload_octets(c.payload.as_ref());
            }
            removed += 1;
        }
        if removed > 0 && !self.directed.is_empty() {
            self.prune_directed();
        }
        removed
    }

    /// Removes a change from the history. Readers that have not got it
    /// yet are sent a GAP instead.
    pub fn remove_change(&mut self, sn: SequenceNumber) -> bool {
        self.directed.remove(&sn);
        match self.history.remove(&sn) {
            Some(c) => {
                self.history_octets -= payload_octets(c.payload.as_ref());
                true
            }
            None => false,
        }
    }

    /// Whether the change `sn` is in the history.
    pub fn contains(&self, sn: SequenceNumber) -> bool {
        self.history.contains_key(&sn)
    }

    /// The changes in the history, in order.
    pub fn changes(&self) -> impl Iterator<Item = &Change> {
        self.history.values()
    }

    /// Matches a reliable reader (`matched_reader_add`). It is sent the
    /// whole history. Matching a reader again only updates its locators.
    pub fn add_reader(&mut self, guid: Guid, unicast: Vec<Locator>, multicast: Vec<Locator>) {
        self.add_matched_reader(
            guid,
            MatchedReader {
                unicast,
                multicast,
                reliable: true,
                history: true,
            },
        );
    }

    /// Matches a reader (`matched_reader_add`), reliable or best-effort.
    /// Matching a reader again only updates its locators.
    pub fn add_matched_reader(&mut self, guid: Guid, m: MatchedReader) {
        // A VOLATILE writer starts the reader after what is written now
        // (the filter applied when the proxy is made, 8.4.9.2 T1).
        let start = if m.history {
            SequenceNumber(1)
        } else {
            SequenceNumber(self.last_sn.0 + 1)
        };
        let before = SequenceNumber(start.0 - 1);
        let p = self.readers.entry(guid).or_insert(ReaderProxy {
            unicast: Vec::new(),
            multicast: Vec::new(),
            reliable: m.reliable,
            start,
            highest_sent: before,
            acked: before,
            asked: before,
            unasked_octets: 0,
            requested: BTreeSet::new(),
            requested_fragments: BTreeMap::new(),
            last_nackfrag: None,
            repair_at: None,
            last_acknack: None,
            // A new reliable reader is sent a HEARTBEAT at once, even with
            // nothing to send: it learns the writer's range before any
            // data, without waiting for its own first ACKNACK to get
            // here (some implementations, OpenDDS among them, only take
            // data from a writer once they have its HEARTBEAT).
            heartbeat_due: m.reliable,
            steady_first: false,
            protection: None,
        });
        p.unicast = m.unicast;
        p.multicast = m.multicast;
    }

    /// Has the HEARTBEATs to `reader` keep their first sequence number at
    /// the start of its range (1, or the first written after a VOLATILE
    /// match) rather than give the first change kept. A change no longer
    /// kept that the reader then asks for is answered with a GAP, so it
    /// learns of it one round trip later. For OpenDDS readers (3.31 at
    /// least), which take time proportional to the first sequence number
    /// to handle each HEARTBEAT (rustorb-dds#124).
    pub fn steady_heartbeat_first(&mut self, reader: &Guid) {
        if let Some(p) = self.readers.get_mut(reader) {
            p.steady_first = true;
        }
    }

    /// Has the DATA_FRAGs to `reader` protected each on its own by
    /// `protection`, as the reader's implementation expects (see
    /// [`FragmentProtection`]).
    pub fn protect_fragments(&mut self, reader: &Guid, protection: Arc<dyn FragmentProtection>) {
        if let Some(p) = self.readers.get_mut(reader) {
            p.protection = Some(protection);
        }
    }

    /// Unmatches a reader (`matched_reader_remove`).
    pub fn remove_reader(&mut self, guid: &Guid) -> bool {
        self.readers.remove(guid).is_some()
    }

    /// Unmatches every reader of a participant.
    pub fn remove_readers_of(&mut self, prefix: &GuidPrefix) {
        self.readers.retain(|g, _| g.prefix != *prefix);
    }

    /// The matched readers.
    pub fn readers(&self) -> impl Iterator<Item = &Guid> {
        self.readers.keys()
    }

    /// The locators a matched reader is sent to: its unicast ones, or
    /// its multicast ones if it has no unicast one.
    pub fn reader_destination(&self, guid: &Guid) -> Option<Vec<Locator>> {
        let p = self.readers.get(guid)?;
        Some(destination(&p.unicast, &p.multicast))
    }

    /// Whether every matched reader has acknowledged `sn` (a best-effort
    /// reader, once it was sent).
    pub fn is_acked_by_all(&self, sn: SequenceNumber) -> bool {
        self.readers.values().all(|r| r.acked >= sn)
    }

    /// Whether the matched readers of participant `prefix` have
    /// acknowledged `sn`; false if it has none.
    pub fn is_acked_by_participant(&self, prefix: &GuidPrefix, sn: SequenceNumber) -> bool {
        let mut readers = self
            .readers
            .iter()
            .filter(|(g, _)| g.prefix == *prefix)
            .peekable();
        readers.peek().is_some() && readers.all(|(_, r)| r.acked >= sn)
    }

    /// The octets of the changes in the history that some matched
    /// reliable reader has not acknowledged.
    pub fn unacknowledged_octets(&self) -> usize {
        let Some(acked) = self
            .readers
            .values()
            .filter(|r| r.reliable)
            .map(|r| r.acked)
            .min()
        else {
            return 0;
        };
        self.history
            .range(SequenceNumber(acked.0 + 1)..)
            .map(|(_, c)| c.payload.as_ref().map_or(0, |p| p.bytes.len()))
            .sum()
    }

    /// Whether some matched reliable reader has not acknowledged `limit`
    /// octets or more of the changes in the history: as
    /// `unacknowledged_octets() >= limit`, without walking the history
    /// when all of it holds less (#173).
    pub fn unacknowledged_octets_reach(&self, limit: usize) -> bool {
        self.history_octets >= limit && self.unacknowledged_octets() >= limit
    }

    /// Whether every matched reliable reader has acknowledged every
    /// change written so far (what `wait_for_acknowledgments` waits for).
    pub fn is_all_acked(&self) -> bool {
        self.readers
            .values()
            .all(|r| !r.reliable || r.acked >= self.last_sn)
    }

    /// Handles an ACKNACK from `reader` (8.4.9.2.8). Duplicates (a count
    /// not above the last one) and ACKNACKs from unmatched readers are
    /// ignored.
    pub fn handle_acknack(&mut self, reader: Guid, a: &AckNack, now: Instant) {
        let Some(p) = self.readers.get_mut(&reader).filter(|p| p.reliable) else {
            return;
        };
        if p.last_acknack.is_some_and(|c| a.count.0 <= c.0) {
            return;
        }
        p.last_acknack = Some(a.count);
        let acked = SequenceNumber(a.reader_sn_state.base().0 - 1);
        // Acknowledging more than was written is not meaningful; cap it.
        p.acked = p.acked.max(acked.min(self.last_sn));
        let mut asked = false;
        for sn in a.reader_sn_state.iter() {
            if sn <= self.last_sn && sn > p.acked {
                p.requested.insert(sn);
                asked = true;
            }
        }
        p.requested.retain(|sn| *sn > p.acked);
        let acked = p.acked;
        p.requested_fragments.retain(|sn, _| *sn > acked);
        if asked && p.repair_at.is_none() {
            p.repair_at = Some(now + self.config.nack_response_delay);
        }
        if !a.final_flag {
            p.heartbeat_due = true;
        }
    }

    /// Handles a NACK_FRAG from `reader` (8.4.14.1): the fragments it
    /// asks for are sent again, like a repair. Duplicates and NACK_FRAGs
    /// from unmatched readers are ignored.
    pub fn handle_nackfrag(&mut self, reader: Guid, n: &NackFrag, now: Instant) {
        let Some(p) = self.readers.get_mut(&reader).filter(|p| p.reliable) else {
            return;
        };
        if p.last_nackfrag.is_some_and(|c| n.count.0 <= c.0) {
            return;
        }
        p.last_nackfrag = Some(n.count);
        let sn = n.writer_sn;
        if sn <= p.acked || sn > self.last_sn {
            return;
        }
        let set = p.requested_fragments.entry(sn).or_default();
        set.extend(n.fragment_number_state.iter().map(|f| f.0));
        if set.is_empty() {
            p.requested_fragments.remove(&sn);
        } else if p.repair_at.is_none() {
            p.repair_at = Some(now + self.config.nack_response_delay);
        }
    }

    /// Builds what is due at `now`: new changes (T4), repairs (T12) and
    /// HEARTBEATs (T7).
    pub fn poll(&mut self, now: Instant) -> Vec<Outgoing> {
        let periodic = self.next_heartbeat.is_none_or(|t| t <= now);
        if periodic {
            self.next_heartbeat = Some(now + self.config.heartbeat_period);
        }
        let ask_all = std::mem::take(&mut self.ask_now) || self.ask_at.is_some_and(|t| t <= now);
        if ask_all {
            self.ask_at = None;
        }
        let batch = self.config.acknowledgment_batch.max(1);
        let mut sent_without_asking = false;
        let header = Header::new(self.vendor_id, self.guid.prefix);
        let writer_id = self.guid.entity_id;
        let frag = self.config.fragmentation;
        let first_sn = self
            .history
            .keys()
            .next()
            .copied()
            .unwrap_or(SequenceNumber(self.last_sn.0 + 1));
        let mut out = Vec::with_capacity(self.readers.len());
        // The readers in order, in a vector kept from one poll to the next
        // rather than made for each written change (#173).
        let mut guids = std::mem::take(&mut self.order);
        guids.clear();
        guids.extend(self.readers.keys().copied());
        guids.sort_unstable();
        for &g in &guids {
            let p = self.readers.get_mut(&g).expect("listed above");
            let mut b = Batcher::new(header, g.prefix, self.config.max_message_size);
            if !p.reliable {
                // Best effort: each new change once, nothing else.
                if p.highest_sent < self.last_sn {
                    let from = SequenceNumber(p.highest_sent.0 + 1);
                    for (sn, c) in self.history.range(from..) {
                        if self.directed.get(sn).is_none_or(|r| *r == g) {
                            b.push_change(g.entity_id, c, &frag, None, p.protection.as_deref());
                        }
                    }
                    p.highest_sent = self.last_sn;
                    p.acked = self.last_sn;
                }
                b.finish_to(&p.unicast, &p.multicast, &mut out);
                continue;
            }
            let mut sent_something = false;
            // Repairs, or changes sent in fragments: the reader may well
            // miss something, so the HEARTBEAT asks it to say what.
            let mut likely_missed = false;
            // Repairs.
            if p.repair_at.is_some_and(|t| t <= now) {
                likely_missed = true;
                p.repair_at = None;
                let mut missing = Vec::new();
                // A change both in an ACKNACK and in a NACK_FRAG: the
                // reader has the other fragments, so only those it asks
                // for are sent. Sending all of them again gives it
                // duplicates of fragments it may already have put
                // together.
                let mut fragments_asked = std::mem::take(&mut p.requested_fragments);
                let requested = std::mem::take(&mut p.requested);
                let mut asked: Vec<(SequenceNumber, Option<BTreeSet<u32>>)> = requested
                    .iter()
                    .filter(|sn| !fragments_asked.contains_key(sn))
                    .map(|sn| (*sn, None))
                    .collect();
                asked.extend(
                    std::mem::take(&mut fragments_asked)
                        .into_iter()
                        .map(|(sn, f)| (sn, Some(f))),
                );
                asked.sort_by_key(|(sn, _)| *sn);
                // At most `max_repair_size` octets of payload, the oldest
                // first, and the rest `repair_interval` later: the reader
                // lost what it asks for, likely to a full socket buffer,
                // and the same burst again would be lost the same way.
                let mut budget = self.config.max_repair_size.max(1);
                for (sn, fragments) in asked {
                    let for_it = self.directed.get(&sn).is_none_or(|r| *r == g);
                    match self.history.get(&sn).filter(|_| sn >= p.start && for_it) {
                        // Left for the next round, `repair_interval` on.
                        Some(_) if budget == 0 => {
                            match fragments {
                                Some(f) => {
                                    p.requested_fragments.insert(sn, f);
                                }
                                None => {
                                    p.requested.insert(sn);
                                }
                            }
                            p.repair_at = Some(now + self.config.repair_interval);
                        }
                        Some(c) => {
                            let size = c.payload.as_ref().map_or(0, |p| p.bytes.len());
                            let cost = match &fragments {
                                Some(f) if frag.needed(c) => {
                                    (f.len() * frag.fragment_size.max(1) as usize).min(size)
                                }
                                _ => size,
                            };
                            b.push_change(
                                g.entity_id,
                                c,
                                &frag,
                                fragments.as_ref(),
                                p.protection.as_deref(),
                            );
                            budget = budget.saturating_sub(cost.max(1));
                        }
                        None => missing.push(sn),
                    }
                }
                missing.sort();
                for s in gaps(g.entity_id, writer_id, &missing) {
                    b.push(s, 32);
                }
                sent_something = true;
            }
            // New changes.
            if p.highest_sent < self.last_sn {
                let mut next = SequenceNumber(p.highest_sent.0 + 1);
                for (sn, c) in self.history.range(next..) {
                    // Directed to another reader: a GAP, with the next.
                    if self.directed.get(sn).is_some_and(|r| *r != g) {
                        continue;
                    }
                    if *sn > next {
                        b.push(
                            gap(g.entity_id, writer_id, next, SequenceNumber(sn.0 - 1)),
                            32,
                        );
                    }
                    likely_missed |= frag.needed(c);
                    p.unasked_octets += c.payload.as_ref().map_or(0, |p| p.bytes.len());
                    b.push_change(g.entity_id, c, &frag, None, p.protection.as_deref());
                    next = SequenceNumber(sn.0 + 1);
                }
                if next <= self.last_sn {
                    b.push(gap(g.entity_id, writer_id, next, self.last_sn), 32);
                }
                p.highest_sent = self.last_sn;
                sent_something = true;
            }
            let unacked = p.acked < self.last_sn;
            // Asked for an answer: when the reader asked for a HEARTBEAT,
            // periodically, when asked to, after repairs or fragments, or
            // once `batch` changes are not acknowledged.
            let ask = unacked
                && (p.heartbeat_due
                    || periodic
                    || ask_all
                    || likely_missed
                    || p.unasked_octets >= ASK_OCTETS
                    || u64::try_from(self.last_sn.0 - p.acked.0.max(p.asked.0))
                        .unwrap_or(u64::MAX)
                        >= batch);
            // No HEARTBEAT after changes that ask nothing: the reader
            // learns of a loss from the next change, or from the HEARTBEAT
            // that asks. Some readers (OpenDDS) take each HEARTBEAT on the
            // path of the data, and the round trip doubles (#124).
            let want_hb = p.heartbeat_due || ask || ((periodic || ask_all) && unacked);
            p.heartbeat_due = false;
            if sent_something && unacked && !ask {
                sent_without_asking = true;
            }
            if ask {
                p.asked = self.last_sn;
                p.unasked_octets = 0;
            }
            if want_hb {
                // A HEARTBEAT after data asks the reader to answer, so it
                // can ask for what it missed (final flag not set). What
                // was written before a VOLATILE match is not available to
                // this reader.
                self.heartbeat_count = self.heartbeat_count.wrapping_add(1);
                let hb = Heartbeat {
                    final_flag: !ask,
                    liveliness_flag: false,
                    reader_id: g.entity_id,
                    writer_id,
                    first_sn: p.heartbeat_first(first_sn),
                    last_sn: self.last_sn,
                    count: Count(self.heartbeat_count),
                    group_info: None,
                };
                b.push_trailer(Submessage::Heartbeat(hb), 32, frag.max_datagram_size);
            }
            b.finish_to(&p.unicast, &p.multicast, &mut out);
        }
        self.order = guids;
        if sent_without_asking {
            // Reset by each change sent: asked once the writer pauses.
            self.ask_at = Some(now + self.config.acknowledgment_delay);
        }
        out
    }

    /// A HEARTBEAT with the final and liveliness flags to every matched
    /// reader, reliable or not: what `assert_liveliness` sends for a
    /// MANUAL_BY_TOPIC writer (8.7.2.2.3). It asks for no reply.
    pub fn liveliness_heartbeat(&mut self) -> Vec<Outgoing> {
        let header = Header::new(self.vendor_id, self.guid.prefix);
        let writer_id = self.guid.entity_id;
        let first_sn = self
            .history
            .keys()
            .next()
            .copied()
            .unwrap_or(SequenceNumber(self.last_sn.0 + 1));
        let mut out = Vec::new();
        let mut guids: Vec<Guid> = self.readers.keys().copied().collect();
        guids.sort();
        for g in guids {
            let p = &self.readers[&g];
            let dest = destination(&p.unicast, &p.multicast);
            let mut b = Batcher::new(header, g.prefix, self.config.max_message_size);
            self.heartbeat_count = self.heartbeat_count.wrapping_add(1);
            b.push(
                Submessage::Heartbeat(Heartbeat {
                    final_flag: true,
                    liveliness_flag: true,
                    reader_id: g.entity_id,
                    writer_id,
                    first_sn: p.heartbeat_first(first_sn),
                    last_sn: self.last_sn,
                    count: Count(self.heartbeat_count),
                    group_info: None,
                }),
                32,
            );
            b.finish(dest, &mut out);
        }
        out
    }

    /// When [`Self::poll`] next has something to do, if no message comes
    /// in before.
    pub fn next_deadline(&self) -> Option<Instant> {
        let mut d = None::<Instant>;
        let mut take = |t: Instant| d = Some(d.map_or(t, |d| d.min(t)));
        for p in self.readers.values() {
            if let Some(t) = p.repair_at {
                take(t);
            }
            if p.highest_sent < self.last_sn || p.heartbeat_due {
                take(Instant::now());
            }
        }
        let unacked = self
            .readers
            .values()
            .any(|p| p.reliable && p.acked < self.last_sn);
        if unacked && self.ask_now {
            take(Instant::now());
        }
        if unacked && let Some(t) = self.ask_at {
            take(t);
        }
        if self
            .readers
            .values()
            .any(|p| p.reliable && p.acked < self.last_sn)
            && let Some(t) = self.next_heartbeat
        {
            take(t);
        }
        d
    }
}

fn data(reader_id: EntityId, c: &Change) -> Submessage {
    Submessage::Data(Data {
        reader_id,
        writer_id: c.writer.entity_id,
        writer_sn: c.sequence_number,
        inline_qos: c.inline_qos.clone(),
        serialized_payload: c.payload.clone(),
        non_standard_payload: false,
    })
}

/// Timing of a [`ReliableReader`] (8.4.10.1).
#[derive(Clone, Debug)]
pub struct ReaderConfig {
    /// How long to wait after a HEARTBEAT before answering it.
    pub heartbeat_response_delay: Duration,
    /// What is held, for each writer, of changes that come as DATA_FRAG.
    pub reassembly: ReassemblyLimits,
}

impl Default for ReaderConfig {
    fn default() -> Self {
        ReaderConfig {
            heartbeat_response_delay: Duration::ZERO,
            reassembly: ReassemblyLimits::default(),
        }
    }
}

#[derive(Debug)]
enum Pending {
    Change(Change),
    /// Sequence numbers up to and including this one will not come.
    Irrelevant(SequenceNumber),
}

/// How many times, and after how long the first time (twice as long
/// each time after), a reader asks again a writer it heard nothing from
/// for a HEARTBEAT: over about 3 s in all.
const FIRST_ASKS: u32 = 6;
const FIRST_ASK_DELAY: Duration = Duration::from_millis(50);

#[derive(Debug)]
struct WriterProxy {
    unicast: Vec<Locator>,
    multicast: Vec<Locator>,
    /// Every sequence number below this one was delivered or will not
    /// come.
    next_expected: SequenceNumber,
    /// What came at or after `next_expected`, out of order.
    pending: BTreeMap<SequenceNumber, Pending>,
    /// The highest sequence number the writer said it has.
    available_max: SequenceNumber,
    last_heartbeat: Option<Count>,
    ack_at: Option<Instant>,
    /// How many ACKNACKs asked for a first HEARTBEAT.
    asked: u32,
    /// Whether `ack_at` is for asking again for a first HEARTBEAT.
    asking: bool,
    /// The ACKNACKs that ask for a first HEARTBEAT have base 0. See
    /// [`ReliableReader::ask_from_zero`].
    from_zero: bool,
    /// Changes of which some fragments are in.
    fragments: Reassembler,
    /// What HEARTBEAT_FRAGs said is available, by sequence number, not
    /// yet answered.
    heartbeat_frags: BTreeMap<SequenceNumber, FragmentNumber>,
    last_heartbeat_frag: Option<Count>,
    /// Changes partly in are asked for whole, with ACKNACK, and not
    /// with NACK_FRAG; while changes keep coming, what is not below the
    /// highest one that came is not asked for. See
    /// [`ReliableReader::ask_whole_changes`].
    whole_changes: bool,
    /// The highest sequence number of which something came.
    highest_received: SequenceNumber,
    /// Whether something new came since the last HEARTBEAT.
    flowing: bool,
    /// Whether something new came between the last two HEARTBEATs.
    flowed: bool,
}

impl WriterProxy {
    /// Takes, in order, what can be delivered: at most `room` changes
    /// when it is given, the next ones waiting in `pending`.
    fn drain(&mut self, out: &mut Vec<Change>, room: &mut Option<usize>) {
        while let Some((&k, e)) = self.pending.first_key_value() {
            if k > self.next_expected {
                break;
            }
            if k == self.next_expected && matches!(e, Pending::Change(_)) && *room == Some(0) {
                break;
            }
            let (_, e) = self.pending.pop_first().expect("looked at above");
            match e {
                Pending::Change(c) => {
                    if k == self.next_expected {
                        out.push(c);
                        self.next_expected.0 += 1;
                        if let Some(n) = room {
                            *n -= 1;
                        }
                    }
                }
                Pending::Irrelevant(end) => {
                    if end >= self.next_expected {
                        self.next_expected = SequenceNumber(end.0 + 1);
                    }
                }
            }
        }
    }

    fn mark_irrelevant(&mut self, start: SequenceNumber, end: SequenceNumber) {
        let start = start.max(self.next_expected);
        if end < start {
            return;
        }
        match self.pending.get(&start) {
            Some(Pending::Irrelevant(e)) if *e >= end => {}
            _ => {
                self.pending.insert(start, Pending::Irrelevant(end));
            }
        }
    }

    /// Forgets the fragments of changes that were delivered or will not
    /// come.
    fn tidy(&mut self) {
        let next = self.next_expected;
        let mut known = Vec::new();
        for sn in self.fragments.incomplete() {
            if sn < next || self.has(sn) {
                known.push(sn);
            }
        }
        for sn in known {
            self.fragments.remove(sn);
        }
        let pending = &self.pending;
        self.heartbeat_frags.retain(|sn, _| {
            *sn >= next
                && !pending.range(..=*sn).any(|(k, e)| match e {
                    Pending::Change(_) => k == sn,
                    Pending::Irrelevant(end) => sn <= end,
                })
        });
    }

    /// Whether the next change to deliver is in, held back for want of
    /// room.
    fn holds(&self) -> bool {
        matches!(
            self.pending.first_key_value(),
            Some((k, Pending::Change(_))) if *k == self.next_expected
        )
    }

    /// Whether some change the writer has is only partly in, so that
    /// fragments are to be asked for.
    fn wants_fragments(&self) -> bool {
        self.fragments
            .incomplete()
            .any(|sn| sn <= self.available_max)
            || !self.heartbeat_frags.is_empty()
    }

    /// Notes that something new of `sn` came.
    fn received(&mut self, sn: SequenceNumber) {
        self.highest_received = self.highest_received.max(sn);
        self.flowing = true;
    }

    /// Whether `sn` (at or after `next_expected`) is known.
    fn has(&self, sn: SequenceNumber) -> bool {
        self.pending.range(..=sn).any(|(k, e)| match e {
            Pending::Change(_) => *k == sn,
            Pending::Irrelevant(end) => sn <= *end,
        })
    }

    /// Missing sequence numbers, from `next_expected` up to what the
    /// writer has, at most 256 of them. A change of which some fragments
    /// are in is not missing: its other fragments are asked for with
    /// NACK_FRAG (8.4.14.1), unless `whole_changes`.
    ///
    /// One pass over `pending` in order, rather than [`Self::has`] for
    /// each number: with many changes pending (a burst with drops) and a
    /// HEARTBEAT with nearly every message, that was most of the receive
    /// thread's time (#127).
    fn missing(&self) -> Vec<SequenceNumber> {
        let mut out = Vec::new();
        let max = if self.whole_changes && self.flowed {
            // The rest is most likely on its way.
            self.available_max
                .min(SequenceNumber(self.highest_received.0 - 1))
        } else {
            self.available_max
        };
        let last = SequenceNumber(max.0.min(self.next_expected.0 + 255));
        if last < self.next_expected {
            return out;
        }
        let mut known = self.pending.range(..=last).peekable();
        // Every number from `next_expected` up to this one is known, as
        // far as the entries taken from `known` so far tell.
        let mut covered = SequenceNumber(self.next_expected.0 - 1);
        let mut sn = self.next_expected;
        while sn <= last {
            while let Some(&(&k, e)) = known.peek() {
                if k > sn {
                    break;
                }
                let end = match e {
                    Pending::Change(_) => k,
                    Pending::Irrelevant(end) => *end,
                };
                covered = covered.max(end);
                known.next();
            }
            if sn > covered && (self.whole_changes || !self.fragments.contains(sn)) {
                out.push(sn);
            }
            sn.0 += 1;
        }
        out
    }
}

/// A reliable reader: the writer proxies of a stateful reader (8.4.10,
/// 8.4.12.2). Changes are delivered once each and, for each writer, in
/// sequence number order.
#[derive(Debug)]
pub struct ReliableReader {
    guid: Guid,
    vendor_id: VendorId,
    config: ReaderConfig,
    writers: FastMap<Guid, WriterProxy>,
    acknack_count: i32,
    nackfrag_count: i32,
    /// How many more changes may be delivered, when that is limited
    /// ([`Self::set_room`]).
    room: Option<usize>,
}

impl ReliableReader {
    /// A reader with no matched writers.
    pub fn new(guid: Guid, vendor_id: VendorId, config: ReaderConfig) -> Self {
        ReliableReader {
            guid,
            vendor_id,
            config,
            writers: FastMap::default(),
            acknack_count: 0,
            nackfrag_count: 0,
            room: None,
        }
    }

    /// Limits how many more changes are delivered (`None`: no limit), as
    /// the room left in the history they go to: a reliable KEEP_ALL
    /// reader at its `max_samples` (DDS 1.4, 2.2.3.19). A change beyond
    /// that is kept, not delivered and not acknowledged, until
    /// [`Self::release`]: the writer keeps it too, and a writer that
    /// waits for acknowledgments waits (#112). Each change delivered
    /// takes one from the room.
    pub fn set_room(&mut self, room: Option<usize>) {
        self.room = room;
    }

    /// Whether some change is held back for want of room.
    pub fn holds(&self) -> bool {
        self.writers.values().any(WriterProxy::holds)
    }

    /// Delivers the changes held back, as many as the room
    /// ([`Self::set_room`]) now takes, and acknowledges them at the next
    /// [`Self::poll`] (from `now`), so that their writers go on.
    pub fn release(&mut self, now: Instant) -> Vec<Change> {
        let mut out = Vec::new();
        let mut guids: Vec<Guid> = self.writers.keys().copied().collect();
        guids.sort();
        for g in guids {
            let p = self.writers.get_mut(&g).expect("listed above");
            if !p.holds() {
                continue;
            }
            let before = out.len();
            p.drain(&mut out, &mut self.room);
            if out.len() > before {
                p.tidy();
                p.ack_at = Some(now);
            }
        }
        out
    }

    /// The reader's GUID.
    pub fn guid(&self) -> Guid {
        self.guid
    }

    /// Matches a writer (`matched_writer_add`). An ACKNACK is sent to it
    /// at the next [`Self::poll`], so that it learns about this reader
    /// early (8.4.2.3.4 allows this). Matching a writer again only
    /// updates its locators.
    pub fn add_writer(
        &mut self,
        guid: Guid,
        unicast: Vec<Locator>,
        multicast: Vec<Locator>,
        now: Instant,
    ) {
        let p = self.writers.entry(guid).or_insert(WriterProxy {
            unicast: Vec::new(),
            multicast: Vec::new(),
            next_expected: SequenceNumber(1),
            pending: BTreeMap::new(),
            available_max: SequenceNumber(0),
            last_heartbeat: None,
            ack_at: Some(now),
            asked: 0,
            asking: false,
            from_zero: false,
            fragments: Reassembler::new(self.config.reassembly, Keep::Lowest),
            heartbeat_frags: BTreeMap::new(),
            last_heartbeat_frag: None,
            whole_changes: false,
            highest_received: SequenceNumber(0),
            flowing: false,
            flowed: false,
        });
        p.unicast = unicast;
        p.multicast = multicast;
    }

    /// Has the ACKNACKs that ask `writer` for its first HEARTBEAT
    /// (see [`Self::add_writer`]) carry an empty set with base 0 and
    /// not 1.
    ///
    /// For Fast DDS writers (2.14 and 3.6 at least). Seen on the wire,
    /// they answer such an ACKNACK of a Fast DDS reader with a HEARTBEAT
    /// at once, but not one with base 1: what a TRANSIENT_LOCAL writer
    /// had then came only after its periodic HEARTBEAT (3 s).
    pub fn ask_from_zero(&mut self, writer: &Guid) {
        if let Some(p) = self.writers.get_mut(writer) {
            p.from_zero = true;
        }
    }

    /// Has the reader ask `writer` for a change of which some fragments
    /// are missing as a whole, in the ACKNACK, rather than for those
    /// fragments with NACK_FRAG (which 8.4.14.1 allows: the writer may
    /// send any of the change again). While changes keep coming from
    /// it, a HEARTBEAT is answered only with what is missing below the
    /// highest change that came; the rest is asked for once nothing new
    /// came between two HEARTBEATs.
    ///
    /// For RustDDS writers (0.15 at least). Seen on the wire, they send
    /// again the fragments a NACK_FRAG asks for at about 8 KiB every
    /// 10 ms but whole changes at full speed, and announce in their
    /// HEARTBEATs about 20 changes they have not sent yet. Asking for
    /// those made them send changes twice, and a burst lost to the
    /// socket's buffer took seconds to repair fragment by fragment
    /// (rustorb-dds#127).
    pub fn ask_whole_changes(&mut self, writer: &Guid) {
        if let Some(p) = self.writers.get_mut(writer) {
            p.whole_changes = true;
        }
    }

    /// Unmatches a writer (`matched_writer_remove`).
    pub fn remove_writer(&mut self, guid: &Guid) -> bool {
        self.writers.remove(guid).is_some()
    }

    /// Unmatches every writer of a participant.
    pub fn remove_writers_of(&mut self, prefix: &GuidPrefix) {
        self.writers.retain(|g, _| g.prefix != *prefix);
    }

    /// The matched writers.
    pub fn writers(&self) -> impl Iterator<Item = &Guid> {
        self.writers.keys()
    }

    /// Handles a DATA from `writer` (8.4.12.2.8) and returns the changes
    /// that can now be delivered. DATA from unmatched writers and
    /// duplicates are ignored.
    pub fn handle_data(&mut self, writer: Guid, d: &Data, timestamp: Option<Time>) -> Vec<Change> {
        self.handle_change(Change {
            writer,
            sequence_number: d.writer_sn,
            inline_qos: d.inline_qos.clone(),
            payload: d.serialized_payload.clone(),
            timestamp,
        })
    }

    /// Handles a DATA_FRAG from `writer` (8.4.14.1) and returns the
    /// changes that can now be delivered: once all its fragments are in,
    /// the change is handled like a DATA.
    pub fn handle_data_frag(
        &mut self,
        writer: Guid,
        d: &DataFrag,
        timestamp: Option<Time>,
    ) -> Vec<Change> {
        let Some(p) = self.writers.get_mut(&writer) else {
            return Vec::new();
        };
        let sn = d.writer_sn;
        if sn < p.next_expected || p.has(sn) {
            return Vec::new();
        }
        p.received(sn);
        match p.fragments.add(writer, d, timestamp) {
            Some(c) => self.handle_change(c),
            None => Vec::new(),
        }
    }

    fn handle_change(&mut self, c: Change) -> Vec<Change> {
        let mut out = Vec::new();
        let Some(p) = self.writers.get_mut(&c.writer) else {
            return out;
        };
        let sn = c.sequence_number;
        if sn < p.next_expected || p.has(sn) {
            return out;
        }
        p.received(sn);
        p.fragments.remove(sn);
        p.heartbeat_frags.remove(&sn);
        p.pending.insert(sn, Pending::Change(c));
        p.available_max = p.available_max.max(sn);
        p.drain(&mut out, &mut self.room);
        p.tidy();
        out
    }

    /// Handles a GAP from `writer` (8.4.12.2.9) and returns the changes
    /// that can now be delivered.
    pub fn handle_gap(&mut self, writer: Guid, g: &Gap) -> Vec<Change> {
        let mut out = Vec::new();
        let Some(p) = self.writers.get_mut(&writer) else {
            return out;
        };
        let base = g.gap_list.base();
        p.mark_irrelevant(g.gap_start, SequenceNumber(base.0 - 1));
        for sn in g.gap_list.iter() {
            p.mark_irrelevant(sn, sn);
        }
        p.drain(&mut out, &mut self.room);
        p.tidy();
        out
    }

    /// Handles a HEARTBEAT from `writer` (8.4.12.2.7) and returns the
    /// changes that can now be delivered: changes the writer no longer
    /// has are given up on. Duplicates (a count not above the last one)
    /// are ignored.
    pub fn handle_heartbeat(&mut self, writer: Guid, h: &Heartbeat, now: Instant) -> Vec<Change> {
        let mut out = Vec::new();
        let Some(p) = self.writers.get_mut(&writer) else {
            return out;
        };
        if p.last_heartbeat.is_some_and(|c| h.count.0 <= c.0) {
            return out;
        }
        p.last_heartbeat = Some(h.count);
        if std::mem::take(&mut p.asking) {
            p.ack_at = None;
        }
        p.flowed = std::mem::take(&mut p.flowing);
        p.mark_irrelevant(p.next_expected, SequenceNumber(h.first_sn.0 - 1));
        p.available_max = p.available_max.max(h.last_sn);
        p.drain(&mut out, &mut self.room);
        p.tidy();
        let liveliness_only = h.liveliness_flag && h.final_flag;
        let wanted = !h.final_flag || !p.missing().is_empty() || p.wants_fragments();
        if !liveliness_only && wanted && p.ack_at.is_none() {
            p.ack_at = Some(now + self.config.heartbeat_response_delay);
        }
        out
    }

    /// Handles a HEARTBEAT_FRAG from `writer` (8.3.8.7): the fragments of
    /// a change it says it has, and this reader misses, are asked for
    /// with NACK_FRAG at the next [`Self::poll`]. Duplicates are ignored.
    pub fn handle_heartbeat_frag(&mut self, writer: Guid, h: &HeartbeatFrag, now: Instant) {
        let Some(p) = self.writers.get_mut(&writer) else {
            return;
        };
        if p.last_heartbeat_frag.is_some_and(|c| h.count.0 <= c.0) {
            return;
        }
        p.last_heartbeat_frag = Some(h.count);
        let sn = h.writer_sn;
        if sn < p.next_expected || p.has(sn) {
            return;
        }
        let last = p.heartbeat_frags.entry(sn).or_insert(h.last_fragment_num);
        *last = (*last).max(h.last_fragment_num);
        if p.ack_at.is_none() || std::mem::take(&mut p.asking) {
            p.ack_at = Some(now + self.config.heartbeat_response_delay);
        }
    }

    /// Builds the ACKNACKs due at `now` (8.4.12.2.5).
    pub fn poll(&mut self, now: Instant) -> Vec<Outgoing> {
        let header = Header::new(self.vendor_id, self.guid.prefix);
        let mut out = Vec::new();
        let mut guids: Vec<Guid> = self.writers.keys().copied().collect();
        guids.sort();
        for g in guids {
            let p = self.writers.get_mut(&g).expect("listed above");
            if !p.ack_at.is_some_and(|t| t <= now) {
                continue;
            }
            p.ack_at = None;
            let again = std::mem::take(&mut p.asking);
            if again && !(p.last_heartbeat.is_none() && p.next_expected == SequenceNumber(1)) {
                // Something came meanwhile: its HEARTBEAT will follow.
                continue;
            }
            let missing = p.missing();
            let base = p.next_expected;
            let num_bits = missing.last().map_or(0, |m| (m.0 - base.0 + 1) as u32);
            let mut set = SequenceNumberSet::new(base, num_bits).expect("base >= 1, <= 256 bits");
            for sn in &missing {
                set.insert(*sn);
            }
            self.acknack_count = self.acknack_count.wrapping_add(1);
            // Before anything came from the writer (the ACKNACK sent when
            // it is matched), ask for a HEARTBEAT: what the writer sent
            // before it was matched here (and so was dropped) is then
            // asked for at once, not at its next periodic HEARTBEAT.
            let first = p.last_heartbeat.is_none() && p.next_expected == SequenceNumber(1);
            // The writer may not have matched this reader yet, and then
            // drops the ACKNACK: ask again, less and less often, until
            // its HEARTBEAT comes (after FIRST_ASKS times its periodic
            // HEARTBEAT is waited for).
            if first && (again || p.asked == 0) && p.asked < FIRST_ASKS {
                p.ack_at = Some(now + FIRST_ASK_DELAY * (1 << p.asked));
                p.asked += 1;
                p.asking = true;
            }
            let set = if first && p.from_zero {
                SequenceNumberSet::empty_at_zero()
            } else {
                set
            };
            let a = Submessage::AckNack(AckNack {
                final_flag: missing.is_empty() && !first,
                reader_id: self.guid.entity_id,
                writer_id: g.entity_id,
                reader_sn_state: set,
                count: Count(self.acknack_count),
            });
            let mut b = Batcher::new(header, g.prefix, usize::MAX);
            b.push(a, 0);
            // NACK_FRAG for the changes partly in, which the writer has
            // all of (HEARTBEAT) or some of (HEARTBEAT_FRAG).
            let mut nacks: BTreeMap<SequenceNumber, FragmentNumberSet> = BTreeMap::new();
            for sn in p.fragments.incomplete() {
                if sn <= p.available_max
                    && let Some(set) = p.fragments.missing(sn, None)
                {
                    nacks.insert(sn, set);
                }
            }
            for (sn, last) in std::mem::take(&mut p.heartbeat_frags) {
                let set = if p.fragments.contains(sn) {
                    p.fragments.missing(sn, Some(last))
                } else {
                    // Nothing of it is in: ask for all it has, up to 256.
                    let n = last.0.min(256);
                    let mut set = FragmentNumberSet::new(FragmentNumber(1), n)
                        .expect("base 1, at most 256 bits");
                    for f in 1..=n {
                        set.insert(FragmentNumber(f));
                    }
                    Some(set)
                };
                if let Some(set) = set {
                    nacks.entry(sn).or_insert(set);
                }
            }
            if p.whole_changes {
                nacks.clear();
            }
            for (sn, set) in nacks {
                self.nackfrag_count = self.nackfrag_count.wrapping_add(1);
                b.push(
                    Submessage::NackFrag(NackFrag {
                        reader_id: self.guid.entity_id,
                        writer_id: g.entity_id,
                        writer_sn: sn,
                        fragment_number_state: set,
                        count: Count(self.nackfrag_count),
                    }),
                    0,
                );
            }
            b.finish(destination(&p.unicast, &p.multicast), &mut out);
        }
        out
    }

    /// The ACKNACKs (and NACK_FRAGs) of [`Self::poll`] for every writer
    /// something came from, at once, without waiting for its HEARTBEAT:
    /// for a reader about to go away, so that a writer that waits for
    /// acknowledgments does not wait for one that will not come.
    pub fn acknowledge_now(&mut self, now: Instant) -> Vec<Outgoing> {
        for p in self.writers.values_mut() {
            if p.next_expected > SequenceNumber(1) || !p.pending.is_empty() {
                p.ack_at = Some(now);
                p.asking = false;
            }
        }
        self.poll(now)
    }

    /// When [`Self::poll`] next has something to do, if no message comes
    /// in before.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.writers.values().filter_map(|p| p.ack_at).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submessage::PayloadKind;
    use crate::types::entity_kind;

    #[test]
    fn a_reader_asks_again_for_a_first_heartbeat() {
        let t = Instant::now();
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        let asks =
            |out: &[Outgoing]| matches!(&subs(out)[..], [Submessage::AckNack(a)] if !a.final_flag);
        assert!(asks(&r.poll(t)));
        // Nothing came (the writer had not matched the reader): again
        // after 50 ms, then after 100 ms more.
        assert!(r.poll(t + Duration::from_millis(49)).is_empty());
        assert!(asks(&r.poll(t + Duration::from_millis(50))));
        assert!(r.poll(t + Duration::from_millis(149)).is_empty());
        assert!(asks(&r.poll(t + Duration::from_millis(150))));
        // The HEARTBEAT came: answered once, and not asked for again.
        let h = Heartbeat {
            final_flag: true,
            liveliness_flag: false,
            reader_id: rguid(2).entity_id,
            writer_id: wguid().entity_id,
            first_sn: SequenceNumber(1),
            last_sn: SequenceNumber(0),
            count: Count(1),
            group_info: None,
        };
        r.handle_heartbeat(wguid(), &h, t + Duration::from_millis(160));
        assert!(r.poll(t + Duration::from_secs(10)).is_empty());
        assert_eq!(r.next_deadline(), None);
    }

    #[test]
    fn a_first_heartbeat_is_asked_for_from_zero_when_told() {
        let t = Instant::now();
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        r.ask_from_zero(&wguid());
        // On the wire (decoding gives base 1 for an empty set with base
        // 0): the low part of the base, after the header (20 octets),
        // INFO_DST (16), the header of ACKNACK (4), the two entity ids
        // and the high part.
        let base = |out: &[Outgoing]| {
            assert!(matches!(&subs(out)[..], [Submessage::AckNack(a)] if !a.final_flag));
            u32::from_le_bytes(out[0].bytes[52..56].try_into().unwrap())
        };
        assert_eq!(base(&r.poll(t)), 0);
        assert_eq!(base(&r.poll(t + Duration::from_millis(50))), 0);
        // Once the writer said what it has, the ACKNACKs are as ever.
        let h = Heartbeat {
            final_flag: false,
            liveliness_flag: false,
            reader_id: rguid(2).entity_id,
            writer_id: wguid().entity_id,
            first_sn: SequenceNumber(1),
            last_sn: SequenceNumber(2),
            count: Count(1),
            group_info: None,
        };
        r.handle_heartbeat(wguid(), &h, t + Duration::from_millis(60));
        assert_eq!(base(&r.poll(t + Duration::from_millis(60))), 1);
    }

    fn wguid() -> Guid {
        Guid::new(
            GuidPrefix([1; 12]),
            EntityId::user([0, 0, 1], entity_kind::USER_WRITER_WITH_KEY),
        )
    }

    fn rguid(n: u8) -> Guid {
        Guid::new(
            GuidPrefix([n; 12]),
            EntityId::user([0, 0, 2], entity_kind::USER_READER_WITH_KEY),
        )
    }

    fn loc(port: u16) -> Vec<Locator> {
        vec![Locator::udpv4(std::net::SocketAddrV4::new(
            std::net::Ipv4Addr::LOCALHOST,
            port,
        ))]
    }

    fn payload(n: u8) -> Option<SerializedPayload> {
        Some(SerializedPayload {
            kind: PayloadKind::Data,
            bytes: vec![0, 1, 0, 0, n, 0, 0, 0].into(),
        })
    }

    /// The entity submessages of the datagrams.
    fn subs(out: &[Outgoing]) -> Vec<Submessage> {
        out.iter()
            .flat_map(|o| Message::decode(&o.bytes).unwrap().submessages)
            .filter(|s| !matches!(s, Submessage::InfoDestination(_)))
            .collect()
    }

    /// Feeds the writer's datagrams to the reader, dropping those whose
    /// index is in `drop`; returns the delivered changes.
    fn deliver(
        r: &mut ReliableReader,
        out: &[Outgoing],
        drop: &[usize],
        now: Instant,
    ) -> Vec<Change> {
        let mut got = Vec::new();
        let mut i = 0;
        for o in out {
            let m = Message::decode(&o.bytes).unwrap();
            for s in m.submessages {
                let w = Guid::new(m.header.guid_prefix, wguid().entity_id);
                match s {
                    Submessage::Data(d) => {
                        if !drop.contains(&i) {
                            got.extend(r.handle_data(w, &d, None));
                        }
                        i += 1;
                    }
                    Submessage::DataFrag(d) => {
                        if !drop.contains(&i) {
                            got.extend(r.handle_data_frag(w, &d, None));
                        }
                        i += 1;
                    }
                    Submessage::Gap(g) => got.extend(r.handle_gap(w, &g)),
                    Submessage::Heartbeat(h) => got.extend(r.handle_heartbeat(w, &h, now)),
                    Submessage::HeartbeatFrag(h) => r.handle_heartbeat_frag(w, &h, now),
                    _ => {}
                }
            }
        }
        got
    }

    /// `WriterProxy::missing` (one pass) gives what asking `has` for
    /// each number gives, for pending changes and irrelevant ranges in
    /// many arrangements (#127).
    #[test]
    fn missing_matches_has_for_each_number() {
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..500 {
            let start = 1 + next(5) as i64;
            let mut p = WriterProxy {
                unicast: Vec::new(),
                multicast: Vec::new(),
                next_expected: SequenceNumber(start),
                pending: BTreeMap::new(),
                available_max: SequenceNumber(start + next(400) as i64 - 20),
                last_heartbeat: None,
                ack_at: None,
                asked: 0,
                asking: false,
                from_zero: false,
                fragments: Reassembler::new(ReassemblyLimits::default(), Keep::Lowest),
                heartbeat_frags: BTreeMap::new(),
                last_heartbeat_frag: None,
                whole_changes: false,
                highest_received: SequenceNumber(0),
                flowing: false,
                flowed: false,
            };
            for _ in 0..next(40) {
                let k = SequenceNumber(start + next(320) as i64);
                if next(4) == 0 {
                    let end = SequenceNumber(k.0 + next(30) as i64);
                    p.pending.insert(k, Pending::Irrelevant(end));
                } else {
                    p.pending.insert(
                        k,
                        Pending::Change(Change {
                            writer: wguid(),
                            sequence_number: k,
                            inline_qos: None,
                            payload: payload(0),
                            timestamp: None,
                        }),
                    );
                }
            }
            let mut naive = Vec::new();
            let mut sn = p.next_expected;
            while sn <= p.available_max && sn.0 < p.next_expected.0 + 256 {
                if !p.has(sn) && !p.fragments.contains(sn) {
                    naive.push(sn);
                }
                sn.0 += 1;
            }
            assert_eq!(p.missing(), naive);
        }
    }

    fn acknacks(w: &mut ReliableWriter, out: &[Outgoing], now: Instant) {
        for o in out {
            let m = Message::decode(&o.bytes).unwrap();
            for s in m.submessages {
                match s {
                    Submessage::AckNack(a) => {
                        w.handle_acknack(Guid::new(m.header.guid_prefix, a.reader_id), &a, now)
                    }
                    Submessage::NackFrag(n) => {
                        w.handle_nackfrag(Guid::new(m.header.guid_prefix, n.reader_id), &n, now)
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn steady_heartbeat_first() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_reader(rguid(3), loc(3), vec![]);
        w.steady_heartbeat_first(&rguid(2));
        for n in 1..=3 {
            w.add_change(None, payload(n));
        }
        w.poll(t);
        let r2 = rguid(2).entity_id;
        let r3 = rguid(3).entity_id;
        let firsts = |w: &mut ReliableWriter| -> Vec<(EntityId, i64)> {
            w.request_acknowledgment();
            subs(&w.poll(t))
                .iter()
                .filter_map(|s| match s {
                    Submessage::Heartbeat(h) => Some((h.reader_id, h.first_sn.0)),
                    _ => None,
                })
                .collect()
        };
        // KEEP_LAST: 1 and 2 go before either reader acknowledged them.
        w.remove_oldest();
        w.remove_oldest();
        assert_eq!(firsts(&mut w), [(r2, 1), (r3, 3)]);
        // Reader 2 asks for 1 to 3: 1 and 2 come as a GAP.
        let a = AckNack {
            reader_id: r2,
            writer_id: wguid().entity_id,
            reader_sn_state: {
                let mut set = SequenceNumberSet::new(SequenceNumber(1), 3).unwrap();
                for n in 1..=3 {
                    set.insert(SequenceNumber(n));
                }
                set
            },
            count: Count(1),
            final_flag: false,
        };
        w.handle_acknack(rguid(2), &a, t);
        let out = w.poll(t + Duration::from_millis(10));
        assert!(subs(&out).iter().any(|s| matches!(s, Submessage::Gap(g)
            if g.reader_id == r2 && g.gap_start == SequenceNumber(1))));
    }

    #[test]
    fn a_reader_acknowledges_at_once_when_asked() {
        // The writer sent 1..=2 without a HEARTBEAT that asks for an
        // answer; the reader, going away, acknowledges them anyway.
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_change(None, payload(1));
        w.add_change(None, payload(2));
        let sent = w.poll(t);
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        r.poll(t);
        let data: Vec<_> = subs(&sent)
            .into_iter()
            .filter(|s| matches!(s, Submessage::Data(_)))
            .collect();
        for s in &data {
            if let Submessage::Data(d) = s {
                r.handle_data(wguid(), d, None);
            }
        }
        assert!(r.poll(t).is_empty());
        let out = r.acknowledge_now(t);
        assert!(matches!(
            &subs(&out)[..],
            [Submessage::AckNack(a)] if a.final_flag && a.reader_sn_state.base() == SequenceNumber(3)
        ));
        acknacks(&mut w, &out, t);
        assert!(w.is_all_acked());
        // A writer nothing came from is not answered.
        let mut idle = ReliableReader::new(rguid(3), VendorId::UNKNOWN, ReaderConfig::default());
        idle.add_writer(wguid(), loc(1), vec![], t);
        idle.poll(t);
        assert!(idle.acknowledge_now(t).is_empty());
    }

    #[test]
    fn a_new_reliable_reader_is_sent_a_heartbeat_at_once() {
        // Even with nothing written, and before its first ACKNACK comes
        // (it may be lost), the reader learns the writer's range.
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        w.poll(t);
        w.add_reader(rguid(2), loc(2), vec![]);
        let out = w.poll(t);
        assert!(out.iter().all(|o| o.locators == loc(2)));
        assert!(matches!(
            &subs(&out)[..],
            [.., Submessage::Heartbeat(h)] if h.first_sn == SequenceNumber(1) && h.last_sn == SequenceNumber(0)
        ));
        // Only once.
        assert!(subs(&w.poll(t)).is_empty());
    }

    #[test]
    fn data_sent_before_the_reader_matched_comes_at_once() {
        // The writer matched the reader first and sent 1..=2, which the
        // reader dropped (it did not know the writer yet). Its first
        // ACKNACK asks for a HEARTBEAT, so they come without waiting for
        // the writer's period (10 s here).
        let t = Instant::now();
        let config = WriterConfig {
            heartbeat_period: Duration::from_secs(10),
            ..WriterConfig::default()
        };
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, config);
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_change(None, payload(1));
        w.add_change(None, payload(2));
        let lost = w.poll(t);
        assert!(!lost.is_empty());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        let first = r.poll(t);
        assert!(matches!(&subs(&first)[..], [Submessage::AckNack(a)] if !a.final_flag));
        acknacks(&mut w, &first, t);
        assert!(deliver(&mut r, &w.poll(t), &[], t).is_empty());
        acknacks(&mut w, &r.poll(t), t);
        let got = deliver(&mut r, &w.poll(t), &[], t);
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn push_lose_and_repair() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        for i in 1..=4 {
            w.add_change(None, payload(i));
        }
        let out = w.poll(t);
        assert_eq!(out[0].locators, loc(2));
        let s = subs(&out);
        assert_eq!(s.len(), 5);
        assert!(matches!(&s[4], Submessage::Heartbeat(h)
            if h.first_sn == SequenceNumber(1) && h.last_sn == SequenceNumber(4) && !h.final_flag));

        // DATA 2 and 3 are lost: only 1 is delivered.
        let got = deliver(&mut r, &out, &[1, 2], t);
        assert_eq!(got.len(), 1);
        let acks = r.poll(t);
        assert_eq!(acks[0].locators, loc(1));
        let Submessage::AckNack(a) = &subs(&acks)[0] else {
            panic!()
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(2));
        assert_eq!(
            a.reader_sn_state.iter().collect::<Vec<_>>(),
            [SequenceNumber(2), SequenceNumber(3)]
        );
        assert!(!a.final_flag);
        acknacks(&mut w, &acks, t);
        assert!(w.is_acked_by_all(SequenceNumber(1)));
        assert!(!w.is_acked_by_all(SequenceNumber(2)));

        let out = w.poll(t);
        let s = subs(&out);
        assert!(matches!(&s[0], Submessage::Data(d) if d.writer_sn == SequenceNumber(2)));
        assert!(matches!(&s[1], Submessage::Data(d) if d.writer_sn == SequenceNumber(3)));
        let got = deliver(&mut r, &out, &[], t);
        let sns: Vec<i64> = got.iter().map(|c| c.sequence_number.0).collect();
        assert_eq!(sns, [2, 3, 4]);
        let acks = r.poll(t);
        let Submessage::AckNack(a) = &subs(&acks)[0] else {
            panic!()
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(5));
        assert!(a.final_flag);
        acknacks(&mut w, &acks, t);
        assert!(w.is_acked_by_all(SequenceNumber(4)));
        // Everything acknowledged: no periodic HEARTBEAT.
        assert!(w.poll(t + Duration::from_secs(5)).is_empty());
        assert_eq!(w.next_deadline(), None);
    }

    #[test]
    fn changes_beyond_the_room_are_held_and_not_acknowledged() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        for i in 1..=4 {
            w.add_change(None, payload(i));
        }
        // Room for two: 3 and 4 are kept back, neither acknowledged nor
        // asked for again.
        r.set_room(Some(2));
        let out = w.poll(t);
        let got = deliver(&mut r, &out, &[], t);
        let sns: Vec<i64> = got.iter().map(|c| c.sequence_number.0).collect();
        assert_eq!(sns, [1, 2]);
        assert!(r.holds());
        let acks = r.poll(t);
        let Submessage::AckNack(a) = &subs(&acks)[0] else {
            panic!()
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(3));
        assert_eq!(a.reader_sn_state.iter().count(), 0);
        acknacks(&mut w, &acks, t);
        assert!(w.is_acked_by_all(SequenceNumber(2)));
        assert!(!w.is_acked_by_all(SequenceNumber(3)));
        // Nothing to repair.
        assert!(
            subs(&w.poll(t))
                .iter()
                .all(|s| !matches!(s, Submessage::Data(_)))
        );

        // Room for one more, then for all.
        r.set_room(Some(1));
        let sns: Vec<i64> = r.release(t).iter().map(|c| c.sequence_number.0).collect();
        assert_eq!(sns, [3]);
        r.set_room(None);
        let sns: Vec<i64> = r.release(t).iter().map(|c| c.sequence_number.0).collect();
        assert_eq!(sns, [4]);
        assert!(!r.holds());
        assert!(r.release(t).is_empty());
        let acks = r.poll(t);
        let Submessage::AckNack(a) = &subs(&acks)[0] else {
            panic!()
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(5));
        acknacks(&mut w, &acks, t);
        assert!(w.is_acked_by_all(SequenceNumber(4)));
    }

    #[test]
    fn removed_changes_become_gaps() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        for i in 1..=5 {
            w.add_change(None, payload(i));
        }
        w.remove_change(SequenceNumber(2));
        w.remove_change(SequenceNumber(3));
        w.remove_change(SequenceNumber(5));
        // A late reader gets the history with GAPs.
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        let out = w.poll(t);
        let got = deliver(&mut r, &out, &[], t);
        let sns: Vec<i64> = got.iter().map(|c| c.sequence_number.0).collect();
        assert_eq!(sns, [1, 4]);
        let s = subs(&out);
        assert!(matches!(&s[1], Submessage::Gap(g)
            if g.gap_start == SequenceNumber(2) && g.gap_list.base() == SequenceNumber(4)));

        // A NACK for a removed change is answered with a GAP.
        let mut set = SequenceNumberSet::new(SequenceNumber(1), 8).unwrap();
        set.insert(SequenceNumber(3));
        w.handle_acknack(
            rguid(2),
            &AckNack {
                final_flag: false,
                reader_id: rguid(2).entity_id,
                writer_id: wguid().entity_id,
                reader_sn_state: set,
                count: Count(1),
            },
            t,
        );
        let s = subs(&w.poll(t));
        assert!(matches!(&s[0], Submessage::Gap(g) if g.gap_start == SequenceNumber(3)));
        assert!(matches!(&s[1], Submessage::Heartbeat(_)));
    }

    #[test]
    fn directed_changes_go_to_their_reader_only() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        let mut r2 = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        let mut r3 = ReliableReader::new(rguid(3), VendorId::UNKNOWN, ReaderConfig::default());
        r2.add_writer(wguid(), loc(1), vec![], t);
        r3.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_reader(rguid(3), loc(3), vec![]);
        for i in 1..=4 {
            let sn = w.add_change(None, payload(i));
            if i % 2 == 0 {
                w.direct(sn, rguid(2 + (i / 2) % 2));
            }
        }
        assert!(w.is_for(SequenceNumber(2), &rguid(3)));
        assert!(!w.is_for(SequenceNumber(2), &rguid(2)));
        let out = w.poll(t);
        let to = |port| -> Vec<Outgoing> {
            out.iter()
                .filter(|o| o.locators == loc(port))
                .cloned()
                .collect()
        };
        let sns =
            |got: Vec<Change>| -> Vec<i64> { got.iter().map(|c| c.sequence_number.0).collect() };
        assert_eq!(sns(deliver(&mut r2, &to(2), &[], t)), [1, 3, 4]);
        assert_eq!(sns(deliver(&mut r3, &to(3), &[], t)), [1, 2, 3]);
        // A repair of a change for another reader is a GAP.
        let mut set = SequenceNumberSet::new(SequenceNumber(2), 8).unwrap();
        set.insert(SequenceNumber(2));
        w.handle_acknack(
            rguid(2),
            &AckNack {
                final_flag: false,
                reader_id: rguid(2).entity_id,
                writer_id: wguid().entity_id,
                reader_sn_state: set,
                count: Count(9),
            },
            t,
        );
        let s = subs(&w.poll(t + Duration::from_secs(1)));
        assert!(s.iter().any(|s| matches!(s, Submessage::Gap(_))));
        assert!(!s.iter().any(|s| matches!(s, Submessage::Data(_))));
        w.remove_change(SequenceNumber(2));
        assert!(w.is_for(SequenceNumber(2), &rguid(2)));
    }

    #[test]
    fn heartbeat_gives_up_on_removed_and_counts_dedupe() {
        let t = Instant::now();
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        // The first poll sends the early ACKNACK.
        assert_eq!(r.poll(t).len(), 1);
        assert!(r.poll(t).is_empty());
        let d = |sn| Data {
            reader_id: EntityId::UNKNOWN,
            writer_id: wguid().entity_id,
            writer_sn: SequenceNumber(sn),
            inline_qos: None,
            serialized_payload: payload(sn as u8),
            non_standard_payload: false,
        };
        assert!(r.handle_data(wguid(), &d(3), None).is_empty());
        let hb = |first, last, count, final_flag| Heartbeat {
            final_flag,
            liveliness_flag: false,
            reader_id: EntityId::UNKNOWN,
            writer_id: wguid().entity_id,
            first_sn: SequenceNumber(first),
            last_sn: SequenceNumber(last),
            count: Count(count),
            group_info: None,
        };
        // The writer no longer has 1 and 2: 3 is delivered.
        let got = r.handle_heartbeat(wguid(), &hb(3, 4, 1, true), t);
        assert_eq!(got.len(), 1);
        // 4 is missing, so an ACKNACK is due even with the final flag.
        let Submessage::AckNack(a) = &subs(&r.poll(t))[0] else {
            panic!()
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(4));
        assert!(a.reader_sn_state.contains(SequenceNumber(4)));
        // Same count again: ignored.
        r.handle_heartbeat(wguid(), &hb(3, 4, 1, false), t);
        assert!(r.poll(t).is_empty());
        // Duplicate DATA is dropped.
        assert_eq!(r.handle_data(wguid(), &d(4), None).len(), 1);
        assert!(r.handle_data(wguid(), &d(4), None).is_empty());
        // Nothing missing and final: no answer.
        r.handle_heartbeat(wguid(), &hb(3, 4, 2, true), t);
        assert!(r.poll(t).is_empty());
        // Unmatched writer: ignored.
        assert!(r.handle_data(rguid(9), &d(5), None).is_empty());
    }

    #[test]
    fn periodic_heartbeat_until_acked() {
        let t = Instant::now();
        let cfg = WriterConfig {
            heartbeat_period: Duration::from_millis(100),
            ..WriterConfig::default()
        };
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, cfg);
        w.add_reader(rguid(2), loc(2), loc(3));
        w.add_reader(rguid(3), vec![], loc(3));
        w.add_change(None, payload(1));
        let out = w.poll(t);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].locators, loc(3));
        assert!(w.poll(t + Duration::from_millis(50)).is_empty());
        let out = w.poll(t + Duration::from_millis(100));
        assert_eq!(out.len(), 2);
        assert!(
            subs(&out)
                .iter()
                .all(|s| matches!(s, Submessage::Heartbeat(_)))
        );
        assert_eq!(w.next_deadline(), Some(t + Duration::from_millis(200)));
        w.remove_reader(&rguid(2));
        w.remove_readers_of(&rguid(3).prefix);
        assert_eq!(w.readers().count(), 0);
    }

    #[test]
    fn acknowledgments_asked_for_in_batches() {
        let t = Instant::now();
        let cfg = WriterConfig {
            heartbeat_period: Duration::from_secs(10),
            acknowledgment_batch: 3,
            acknowledgment_delay: Duration::from_millis(5),
            ..WriterConfig::default()
        };
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, cfg);
        w.add_reader(rguid(2), loc(2), vec![]);
        // The first poll sends the HEARTBEAT for the match; with nothing
        // written, it asks for nothing.
        assert!(matches!(&subs(&w.poll(t))[..], [.., Submessage::Heartbeat(h)] if h.final_flag));
        let finals = |out: &[Outgoing]| -> Vec<bool> {
            subs(out)
                .iter()
                .filter_map(|s| match s {
                    Submessage::Heartbeat(h) => Some(h.final_flag),
                    _ => None,
                })
                .collect()
        };
        // Changes that ask nothing go without a HEARTBEAT.
        w.add_change(None, payload(1));
        assert_eq!(finals(&w.poll(t)), []);
        w.add_change(None, payload(2));
        assert_eq!(finals(&w.poll(t)), []);
        // Three not acknowledged: asks.
        w.add_change(None, payload(3));
        assert_eq!(finals(&w.poll(t)), [false]);
        // Asked already: again only three changes on (#124).
        w.add_change(None, payload(4));
        assert_eq!(finals(&w.poll(t)), []);
        w.add_change(None, payload(5));
        assert_eq!(finals(&w.poll(t)), []);
        w.add_change(None, payload(6));
        assert_eq!(finals(&w.poll(t)), [false]);
        let ack = |w: &mut ReliableWriter, n: i64| {
            let a = AckNack {
                reader_id: rguid(2).entity_id,
                writer_id: wguid().entity_id,
                reader_sn_state: SequenceNumberSet::new(SequenceNumber(n), 0).unwrap(),
                count: Count(n as i32),
                final_flag: true,
            };
            w.handle_acknack(rguid(2), &a, t);
        };
        ack(&mut w, 7);
        w.add_change(None, payload(7));
        assert_eq!(finals(&w.poll(t)), []);
        // A pause of acknowledgment_delay: asks, without data.
        assert_eq!(w.next_deadline(), Some(t + Duration::from_millis(5)));
        assert!(w.poll(t + Duration::from_millis(4)).is_empty());
        let out = w.poll(t + Duration::from_millis(5));
        assert_eq!(finals(&out), [false]);
        assert!(
            subs(&out)
                .iter()
                .all(|s| matches!(s, Submessage::Heartbeat(_)))
        );
        // Asked to ask: at once.
        w.add_change(None, payload(8));
        assert_eq!(finals(&w.poll(t + Duration::from_millis(6))), []);
        w.request_acknowledgment();
        assert_eq!(finals(&w.poll(t + Duration::from_millis(6))), [false]);
        // Once all is acknowledged, nothing more.
        ack(&mut w, 9);
        assert!(w.poll(t + Duration::from_millis(20)).is_empty());
        // A change in fragments: asks at once.
        w.config.fragmentation = Fragmentation {
            max_datagram_size: 64,
            fragment_size: 16,
        };
        w.add_change(
            None,
            Some(SerializedPayload {
                kind: PayloadKind::Data,
                bytes: vec![0; 100].into(),
            }),
        );
        assert_eq!(finals(&w.poll(t + Duration::from_millis(21))), [false]);
    }

    #[test]
    fn best_effort_reader_gets_each_change_once() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        let m = MatchedReader {
            unicast: loc(2),
            multicast: vec![],
            reliable: false,
            history: false,
        };
        w.add_matched_reader(rguid(2), m);
        w.add_change(None, payload(1));
        w.add_change(None, payload(2));
        w.remove_change(SequenceNumber(1));
        let s = subs(&w.poll(t));
        // DATA only: no GAP for 1 and no HEARTBEAT.
        assert_eq!(s.len(), 1);
        assert!(matches!(&s[0], Submessage::Data(d) if d.writer_sn == SequenceNumber(2)));
        assert!(w.is_all_acked());
        assert!(w.is_acked_by_all(SequenceNumber(2)));
        assert!(w.poll(t + Duration::from_secs(5)).is_empty());
        assert_eq!(w.next_deadline(), None);
        // ACKNACKs from it are ignored.
        let set = SequenceNumberSet::new(SequenceNumber(1), 1).unwrap();
        w.handle_acknack(
            rguid(2),
            &AckNack {
                final_flag: false,
                reader_id: rguid(2).entity_id,
                writer_id: wguid().entity_id,
                reader_sn_state: set,
                count: Count(1),
            },
            t,
        );
        assert!(w.poll(t).is_empty());
        assert_eq!(w.remove_acknowledged(), 1);
        assert!(w.is_empty());
    }

    #[test]
    fn volatile_match_starts_after_the_history() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        w.add_reader(rguid(2), loc(2), vec![]);
        for i in 1..=3 {
            w.add_change(None, payload(i));
        }
        w.poll(t);
        // Reader 2 has not acknowledged, so 1..=3 stay in the history.
        assert_eq!(w.remove_acknowledged(), 0);
        let mut r = ReliableReader::new(rguid(3), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        let m = MatchedReader {
            unicast: loc(3),
            multicast: vec![],
            reliable: true,
            history: false,
        };
        w.add_matched_reader(rguid(3), m);
        // Nothing is sent to it for 1..=3, and its early ACKNACK (which
        // acknowledges nothing) does not bring them either: only the
        // HEARTBEAT it asks for, which says 1..=3 are not for it.
        acknacks(&mut w, &r.poll(t), t);
        for o in w.poll(t).iter().filter(|o| o.locators == loc(3)) {
            for s in Message::decode(&o.bytes).unwrap().submessages {
                match s {
                    Submessage::Heartbeat(h) => assert_eq!(h.first_sn, SequenceNumber(4)),
                    Submessage::InfoDestination(_) | Submessage::InfoTimestamp(_) => {}
                    other => panic!("{other:?}"),
                }
            }
        }
        // A request for 2 anyway is not answered with the DATA: for this
        // reader, 1..=3 count as acknowledged.
        let mut set = SequenceNumberSet::new(SequenceNumber(1), 4).unwrap();
        set.insert(SequenceNumber(2));
        w.handle_acknack(
            rguid(3),
            &AckNack {
                final_flag: true,
                reader_id: rguid(3).entity_id,
                writer_id: wguid().entity_id,
                reader_sn_state: set,
                count: Count(100),
            },
            t,
        );
        assert!(
            subs(
                &w.poll(t)
                    .into_iter()
                    .filter(|o| o.locators == loc(3))
                    .collect::<Vec<_>>()
            )
            .iter()
            .all(|s| !matches!(s, Submessage::Data(_)))
        );
        // New changes reach it, with a HEARTBEAT that starts after 3.
        w.add_change(None, payload(4));
        let out: Vec<Outgoing> = w
            .poll(t)
            .into_iter()
            .filter(|o| o.locators == loc(3))
            .collect();
        assert!(subs(&out).iter().any(|s| matches!(s,
            Submessage::Heartbeat(h) if h.first_sn == SequenceNumber(4)
                && h.last_sn == SequenceNumber(4))));
        let got = deliver(&mut r, &out, &[], t);
        let sns: Vec<i64> = got.iter().map(|c| c.sequence_number.0).collect();
        assert_eq!(sns, [4]);
        let Submessage::AckNack(a) = &subs(&r.poll(t))[0] else {
            panic!()
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(5));
        assert!(a.final_flag);
    }

    #[test]
    fn timestamps_go_in_info_ts() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, WriterConfig::default());
        w.add_reader(rguid(2), loc(2), vec![]);
        let ts = Time {
            seconds: 10,
            fraction: 0,
        };
        w.add_change_at(None, payload(1), Some(ts));
        w.add_change_at(None, payload(2), Some(ts));
        w.add_change(None, payload(3));
        let out = w.poll(t);
        let m = Message::decode(&out[0].bytes).unwrap();
        let kinds: Vec<String> = m
            .submessages
            .iter()
            .map(|s| match s {
                Submessage::InfoDestination(_) => "dst".to_owned(),
                Submessage::InfoTimestamp(i) => format!("ts {:?}", i.timestamp.map(|t| t.seconds)),
                Submessage::Data(d) => format!("data {}", d.writer_sn.0),
                Submessage::Heartbeat(_) => "hb".to_owned(),
                _ => "other".to_owned(),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "dst",
                "ts Some(10)",
                "data 1",
                "data 2",
                "ts None",
                "data 3",
                "hb"
            ]
        );
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        let got = crate::receiver::receive(&out[0].bytes, rguid(2).prefix)
            .unwrap()
            .1;
        let stamps: Vec<Option<Time>> = got
            .iter()
            .filter(|x| matches!(x.submessage, Submessage::Data(_)))
            .map(|x| x.timestamp)
            .collect();
        assert_eq!(stamps, [Some(ts), Some(ts), None]);
    }

    fn big(n: u8, size: usize) -> Option<SerializedPayload> {
        let mut bytes = vec![0, 1, 0, 0];
        bytes.extend((0..size).map(|i| (i as u8).wrapping_mul(n)));
        Some(SerializedPayload {
            kind: PayloadKind::Data,
            bytes: bytes.into(),
        })
    }

    fn frag_config() -> WriterConfig {
        WriterConfig {
            max_message_size: 1200,
            fragmentation: Fragmentation {
                max_datagram_size: 1500,
                fragment_size: 500,
            },
            ..WriterConfig::default()
        }
    }

    #[test]
    fn large_changes_are_fragmented_and_repaired() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, frag_config());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        // 1: small, as DATA. 2 and 3: 4004 octets, 9 fragments of 500 in
        // DATA_FRAGs of 2 fragments (each message at most 1200 octets).
        w.add_change(None, payload(1));
        w.add_change(None, big(2, 4000));
        w.add_change(None, big(3, 4000));
        let out = w.poll(t);
        assert!(out.iter().all(|o| o.bytes.len() <= 1200));
        let s = subs(&out);
        let frags: Vec<(i64, u32, u16)> = s
            .iter()
            .filter_map(|s| match s {
                Submessage::DataFrag(d) => Some((
                    d.writer_sn.0,
                    d.fragment_starting_num.0,
                    d.fragments_in_submessage,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            frags[..5],
            [(2, 1, 2), (2, 3, 2), (2, 5, 2), (2, 7, 2), (2, 9, 1)]
        );
        assert_eq!(frags.len(), 10);

        // Lost: the DATA_FRAG with fragments 3-4 of change 2 (index 2
        // counting the DATA), and the first one of change 3 (index 6).
        let got = deliver(&mut r, &out, &[2, 6], t);
        assert_eq!(got.len(), 1);
        let acks = r.poll(t);
        let s = subs(&acks);
        // ACKNACK: 2 and 3 are not missing whole, so the ACKNACK only
        // acknowledges 1; a NACK_FRAG for each.
        let Submessage::AckNack(a) = &s[0] else {
            panic!("{s:?}")
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(2));
        assert_eq!(a.reader_sn_state.iter().count(), 0);
        let nacks: Vec<(i64, Vec<u32>)> = s[1..]
            .iter()
            .map(|s| match s {
                Submessage::NackFrag(n) => (
                    n.writer_sn.0,
                    n.fragment_number_state.iter().map(|f| f.0).collect(),
                ),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(nacks, [(2, vec![3, 4]), (3, vec![1, 2])]);
        acknacks(&mut w, &acks, t);

        // Only the missing fragments come again.
        let out = w.poll(t);
        let s = subs(&out);
        let resent: Vec<(i64, u32, u16)> = s
            .iter()
            .filter_map(|s| match s {
                Submessage::DataFrag(d) => Some((
                    d.writer_sn.0,
                    d.fragment_starting_num.0,
                    d.fragments_in_submessage,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(resent, [(2, 3, 2), (3, 1, 2)]);
        let got = deliver(&mut r, &out, &[], t);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].payload, big(2, 4000));
        assert_eq!(got[1].payload, big(3, 4000));
        acknacks(&mut w, &r.poll(t), t);
        assert!(w.is_all_acked());
    }

    /// A toy protection: the history holds the sample after two octets
    /// 0xAA; a DATA_FRAG's payload is the fragments between 0xC0 and three
    /// octets 0xF0.
    #[derive(Debug)]
    struct Toy;

    impl FragmentProtection for Toy {
        fn unprotect(&self, payload: &[u8]) -> Option<crate::Octets> {
            payload
                .strip_prefix(&[0xAA, 0xAA])
                .map(|p| p.to_vec().into())
        }
        fn protect(&self, fragments: &[u8]) -> Vec<u8> {
            let mut out = vec![0xC0];
            out.extend_from_slice(fragments);
            out.extend_from_slice(&[0xF0; 3]);
            out
        }
        fn overhead(&self) -> usize {
            4
        }
    }

    #[test]
    fn fragments_protected_on_their_own_for_one_reader() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, frag_config());
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_reader(rguid(3), loc(3), vec![]);
        w.protect_fragments(&rguid(3), Arc::new(Toy));
        let plain = big(2, 4000).unwrap().bytes;
        let mut protected = vec![0xAA, 0xAA];
        protected.extend_from_slice(&plain);
        w.add_change(
            None,
            Some(SerializedPayload {
                kind: PayloadKind::Data,
                bytes: protected.clone().into(),
            }),
        );
        let out = w.poll(t);
        assert!(out.iter().all(|o| o.bytes.len() <= 1200));
        let frags = |port: u16| -> Vec<DataFrag> {
            let o: Vec<Outgoing> = out
                .iter()
                .filter(|o| o.locators == loc(port))
                .cloned()
                .collect();
            subs(&o)
                .into_iter()
                .filter_map(|s| match s {
                    Submessage::DataFrag(d) => Some(d),
                    _ => None,
                })
                .collect()
        };
        // Reader 2: the protected sample, split.
        let whole: Vec<u8> = frags(2)
            .iter()
            .flat_map(|d| d.serialized_payload.to_vec())
            .collect();
        assert_eq!(whole, protected);
        // Reader 3: the unprotected sample, split, each payload protected
        // and read back whole (longer than its fragments).
        let f3 = frags(3);
        assert!(f3.len() > 1);
        let mut whole = Vec::new();
        for d in &f3 {
            assert_eq!(d.sample_size as usize, plain.len());
            let p = &d.serialized_payload;
            assert_eq!(p.len(), d.fragments_len() + 4);
            assert_eq!((p[0], &p[p.len() - 3..]), (0xC0, &[0xF0; 3][..]));
            whole.extend_from_slice(&p[1..p.len() - 3]);
        }
        assert_eq!(whole, plain.to_vec());
    }

    #[test]
    fn a_change_lost_whole_is_nacked_whole() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, frag_config());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_change(None, big(1, 2000));
        let out = w.poll(t);
        // All 3 DATA_FRAGs are lost.
        assert!(deliver(&mut r, &out, &[0, 1, 2], t).is_empty());
        let acks = r.poll(t);
        let s = subs(&acks);
        assert_eq!(s.len(), 1);
        let Submessage::AckNack(a) = &s[0] else {
            panic!()
        };
        assert_eq!(
            a.reader_sn_state.iter().collect::<Vec<_>>(),
            [SequenceNumber(1)]
        );
        acknacks(&mut w, &acks, t);
        let got = deliver(&mut r, &w.poll(t), &[], t);
        assert_eq!(got[0].payload, big(1, 2000));
    }

    #[test]
    fn unacknowledged_octets_count_what_a_reader_lacks() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, frag_config());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        assert_eq!(w.unacknowledged_octets(), 0);
        w.add_reader(rguid(2), loc(2), vec![]);
        for i in 1..=3 {
            w.add_change(None, big(i, 2000));
        }
        let one = 2000 + 4;
        assert_eq!(w.unacknowledged_octets(), 3 * one);
        let out = w.poll(t);
        assert_eq!(deliver(&mut r, &out, &[], t).len(), 3);
        acknacks(&mut w, &r.poll(t), t);
        assert_eq!(w.unacknowledged_octets(), 0);
    }

    #[test]
    fn repairs_go_out_a_little_at_a_time() {
        let t = Instant::now();
        let config = WriterConfig {
            max_repair_size: 3000,
            repair_interval: Duration::from_millis(1),
            ..frag_config()
        };
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, config);
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        w.add_reader(rguid(2), loc(2), vec![]);
        for i in 1..=3 {
            w.add_change(None, big(i, 2000));
        }
        // All 9 DATA_FRAGs (3 for each change) are lost.
        let out = w.poll(t);
        assert!(deliver(&mut r, &out, &(0..9).collect::<Vec<_>>(), t).is_empty());
        acknacks(&mut w, &r.poll(t), t);
        let resent = |out: &[Outgoing]| -> Vec<i64> {
            let mut sns: Vec<i64> = subs(out)
                .iter()
                .filter_map(|s| match s {
                    Submessage::DataFrag(d) => Some(d.writer_sn.0),
                    _ => None,
                })
                .collect();
            sns.dedup();
            sns
        };
        // 2004 octets of change 1 leave 996 of the 3000: change 2 too.
        let out = w.poll(t);
        assert_eq!(resent(&out), [1, 2]);
        let got = deliver(&mut r, &out, &[], t);
        assert_eq!(got.len(), 2);
        // Change 3 waits for repair_interval.
        assert!(resent(&w.poll(t + Duration::from_micros(500))).is_empty());
        let out = w.poll(t + Duration::from_millis(1));
        assert_eq!(resent(&out), [3]);
        let got = deliver(&mut r, &out, &[], t);
        assert_eq!(got[0].payload, big(3, 2000));
    }

    #[test]
    fn whole_changes_are_asked_for_and_not_what_is_on_its_way() {
        let t = Instant::now();
        let mut w = ReliableWriter::new(wguid(), VendorId::UNKNOWN, frag_config());
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        r.ask_whole_changes(&wguid());
        r.poll(t);
        w.add_reader(rguid(2), loc(2), vec![]);
        w.add_change(None, payload(1));
        w.add_change(None, big(2, 4000));
        w.add_change(None, big(3, 4000));
        let out = w.poll(t);
        // Lost: fragments 3-4 of change 2 and 1-2 of change 3.
        let got = deliver(&mut r, &out, &[2, 6], t);
        assert_eq!(got.len(), 1);
        // 2 is asked for whole, with no NACK_FRAG. 3, the highest that
        // came, is taken to be still on its way.
        let s = subs(&r.poll(t));
        assert_eq!(s.len(), 1, "{s:?}");
        let Submessage::AckNack(a) = &s[0] else {
            panic!("{s:?}")
        };
        assert_eq!(a.reader_sn_state.base(), SequenceNumber(2));
        assert_eq!(
            a.reader_sn_state.iter().collect::<Vec<_>>(),
            [SequenceNumber(2)]
        );
        // A HEARTBEAT with nothing new before it: 3 is asked for too.
        let hb = Heartbeat {
            final_flag: false,
            liveliness_flag: false,
            reader_id: EntityId::UNKNOWN,
            writer_id: wguid().entity_id,
            first_sn: SequenceNumber(1),
            last_sn: SequenceNumber(3),
            count: Count(1000),
            group_info: None,
        };
        r.handle_heartbeat(wguid(), &hb, t);
        let acks = r.poll(t);
        let s = subs(&acks);
        assert_eq!(s.len(), 1, "{s:?}");
        let Submessage::AckNack(a) = &s[0] else {
            panic!("{s:?}")
        };
        assert_eq!(
            a.reader_sn_state.iter().collect::<Vec<_>>(),
            [SequenceNumber(2), SequenceNumber(3)]
        );
        // Both come again whole and are delivered.
        acknacks(&mut w, &acks, t);
        let got = deliver(&mut r, &w.poll(t), &[], t);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].payload, big(2, 4000));
        assert_eq!(got[1].payload, big(3, 4000));
    }

    #[test]
    fn heartbeat_frag_asks_for_what_the_writer_has() {
        let t = Instant::now();
        let mut r = ReliableReader::new(rguid(2), VendorId::UNKNOWN, ReaderConfig::default());
        r.add_writer(wguid(), loc(1), vec![], t);
        r.poll(t);
        let hb = |count, last| HeartbeatFrag {
            reader_id: rguid(2).entity_id,
            writer_id: wguid().entity_id,
            writer_sn: SequenceNumber(1),
            last_fragment_num: FragmentNumber(last),
            count: Count(count),
        };
        r.handle_heartbeat_frag(wguid(), &hb(1, 3), t);
        // A duplicate is ignored.
        r.handle_heartbeat_frag(wguid(), &hb(1, 9), t);
        let s = subs(&r.poll(t));
        let Submessage::NackFrag(n) = &s[1] else {
            panic!("{s:?}")
        };
        assert_eq!(
            n.fragment_number_state
                .iter()
                .map(|f| f.0)
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(r.next_deadline(), None);
    }
}
