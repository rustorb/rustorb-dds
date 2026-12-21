//! `DomainParticipant` and the thread that runs discovery and receives
//! data for it.

use rustorb_rtps::fasthash::FastMap;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustorb_rtps::Octets;
use rustorb_rtps::frag::{Keep, Reassembler, ReassemblyLimits};
use rustorb_rtps::pl::pid;
use rustorb_rtps::qos::{DurabilityKind, LivelinessKind, ReliabilityKind};
use rustorb_rtps::receiver::receive_shared;
use rustorb_rtps::reliable::Outgoing;
use rustorb_rtps::reliable::{
    Change, MatchedReader, ReaderConfig, ReliableReader, ReliableWriter, WriterConfig,
};
use rustorb_rtps::sedp::{EndpointData, Match, Sedp, SedpConfig, SedpEvent, match_endpoints};
use rustorb_rtps::spdp::{ParticipantData, ParticipantEvent, Spdp, SpdpConfig};
use rustorb_rtps::spdp_secure::SpdpSecure;
use rustorb_rtps::typelookup::{TypeLookup, TypeLookupReplied};
use rustorb_rtps::udp::{
    Channel, Datagram, Incoming as UdpIncoming, UdpConfig, UdpTransport, UserHandler,
    select_unicast,
};
use rustorb_rtps::wlp::{self, Wlp};
use rustorb_rtps::{
    Data, DataFrag, Endianness, EntityId, Guid, GuidPrefix, Locator, Parameter, ParameterList,
    PayloadKind, SampleIdentity, SequenceNumber, SerializedPayload, Submessage, Time, VendorId,
};
use rustorb_typesupport::TopicType;
use rustorb_xtypes::dynamic::{ContentFilter, DynamicData, DynamicType, DynamicTypeBuilderFactory};
use rustorb_xtypes::type_object::{TypeIdentifier, TypeInformation, TypeObject};
use rustorb_xtypes::typelookup::{
    GetTypeDependenciesIn, GetTypesIn, TypeLookupCall, TypeLookupReturn,
};
use rustorb_xtypes::types::{DescribeType, TypeObjects};

use crate::condition::{GuardCondition, Waker};
use crate::error::{Error, Result};
use crate::instance::{self, Incoming, InstanceHandle, ReaderHistory};
use crate::listener::{
    AnyDataReader, AnyDataWriter, DomainParticipantListener, PublisherEntity, PublisherListener,
    SubscriberEntity, SubscriberListener, TopicListener,
};
use crate::persistent::{Record, Store};
use crate::publisher::Publisher;
use crate::qos::{DataReaderQos, DataWriterQos, History, PublisherQos, SubscriberQos};
#[cfg(feature = "security")]
use crate::security::{PeerEvent, Security, SecurityConfig};
use crate::status::{
    DeadlineMissedStatus, Deadlines, IncompatibleQosStatus, InconsistentTopicStatus,
    LivelinessChangedStatus, LivelinessLostStatus, MatchedStatus, SampleLostStatus,
    SampleRejectedStatus, StatusMask,
};
use crate::subscriber::Subscriber;
use crate::topic::{ContentFilteredTopic, Topic};
use crate::typed::{Dynamic, KeyOps, Raw, RawSample, Typed};
#[cfg(feature = "security")]
use rustorb_dds_security::access::ProtectionKind;
#[cfg(feature = "security")]
use rustorb_dds_security::psk::{PskConfig, PskProtection};

/// The vendor id sent in RTPS headers. rustorb has no vendor id from the
/// OMG yet, so this is `VENDORID_UNKNOWN` (DDSI-RTPS 2.5, 8.3.3.1.3).
pub const VENDOR_ID: VendorId = VendorId::UNKNOWN;

/// Settings of a [`DomainParticipant`].
#[derive(Clone, Debug)]
pub struct ParticipantConfig {
    /// The UDP settings: interfaces, port numbers, participant id.
    pub udp: UdpConfig,
    /// How often the participant announces itself (SPDP).
    pub announce_period: Duration,
    /// How long other participants keep this one without hearing from it
    /// (SPDP lease duration).
    pub lease_duration: Duration,
    /// The timing of the user writers (HEARTBEAT period, NACK response
    /// delay, message size; DDSI-RTPS 2.5, 8.4.7.1).
    pub writer: WriterConfig,
    /// The timing of the reliable user readers (HEARTBEAT response delay,
    /// 8.4.10.1).
    pub reader: ReaderConfig,
    /// For testing: drop user-traffic datagrams received (DATA,
    /// HEARTBEAT, GAP, ACKNACK) at random, one in `n` on average, as if
    /// they were lost on the way. `None`, the default, drops nothing.
    pub drop_one_in: Option<u32>,
    /// USER_DATA of the participant (DDS 1.4, 2.2.3.1): octets announced
    /// to the other participants with SPDP. Empty by default. ROS 2
    /// announces `enclave=/;` here.
    pub user_data: Vec<u8>,
    /// Whether to exchange messages with the participants of rustorb-dds
    /// on this host through shared memory rather than UDP (feature `shm`;
    /// true by default). Others are reached by UDP either way.
    pub shared_memory: bool,
    /// Whether SPDP announces a `defaultMulticastLocatorList` (the
    /// multicast group on the user multicast port), so that remote
    /// writers may send user data to this participant's readers by
    /// multicast. False by default, as in Fast DDS: an implementation
    /// that prefers multicast when it is offered (RustDDS) then sends
    /// to one reader on this host through multicast loopback, in small
    /// datagrams, at two to four times the round trip of unicast (#125).
    pub user_multicast: bool,
    /// Whether the writers and readers announce the TypeInformation of
    /// their types (DDS-XTypes 1.3, 7.6.3.2.2), when their type is
    /// registered. True by default. With it, a writer and a reader that
    /// both announce one match by the assignability of their types;
    /// without it, an endpoint of this participant matches by the name
    /// of its type alone (7.6.3.4.2). ROS 2 names its types so that the
    /// name says the type, and Fast DDS 3 (ROS 2 Kilted and later) does
    /// not match an endpoint whose TypeInformation it cannot resolve to
    /// the type it has: a participant of ROS 2 nodes turns this off
    /// (rustorb-dds-ros2 does).
    pub type_information: bool,
    /// The directory of the files in which PERSISTENT writers keep their
    /// samples. `None`, the default, is the `RUSTORB_DDS_PERSISTENCE_DIR`
    /// environment variable when it is set, and otherwise
    /// `rustorb-dds-persistent` in the current directory. The property
    /// [`Self::PERSISTENCE_DIRECTORY`] sets it too.
    pub persistence_directory: Option<std::path::PathBuf>,
    /// DDS Security (feature `security`): the participant's identity,
    /// governance and permissions. `None`, the default, joins without
    /// security.
    #[cfg(feature = "security")]
    pub security: Option<SecurityConfig>,
    /// Protection of the RTPS messages with a pre-shared key (feature
    /// `security`, DDS Security 1.2, 10.5.2.1.3). With [`Self::security`],
    /// the governance's `rtps_psk_protection_kind` says whether and how
    /// it is used. Without it, the participant uses the PSK plugins
    /// (DDS:Auth:PSK, DDS:Access:PSK and DDS:Crypto:PSK, 10.7 to 10.9):
    /// no authentication nor access control, and every RTPS message
    /// protected as [`PskConfig::protection_kind`] says (ENCRYPT by
    /// default). `None`, the default, uses no pre-shared key.
    #[cfg(feature = "security")]
    pub psk: Option<PskConfig>,
}

impl ParticipantConfig {
    /// The defaults for a domain: the system's interfaces, the default
    /// ports, an announcement every 3 s and a lease of 20 s.
    ///
    /// The announcement period is shorter than SPDP's suggested 30 s so
    /// that participants find each other quickly in a small domain.
    /// Writers send a HEARTBEAT every 200 ms while some reliable reader
    /// has not acknowledged everything, and ask the readers to
    /// acknowledge every 64 samples (or 1 MiB, or half the history of a
    /// KEEP_ALL writer with resource limits) and 1 ms after the last one,
    /// not each sample.
    pub fn new(domain_id: u32) -> Self {
        ParticipantConfig {
            udp: UdpConfig::new(domain_id),
            announce_period: Duration::from_secs(3),
            lease_duration: Duration::from_secs(20),
            writer: WriterConfig {
                heartbeat_period: Duration::from_millis(200),
                // A stream of samples is acknowledged every 64 samples
                // (or 1 MiB, or half a KEEP_ALL writer's history), and
                // once it pauses, rather than sample by sample (#111).
                // Each ACKNACK costs the writer's process a wake-up and
                // the participant's lock (#173).
                acknowledgment_batch: 64,
                acknowledgment_delay: Duration::from_millis(1),
                ..WriterConfig::default()
            },
            reader: ReaderConfig::default(),
            drop_one_in: None,
            user_data: Vec::new(),
            shared_memory: true,
            user_multicast: false,
            type_information: true,
            persistence_directory: None,
            #[cfg(feature = "security")]
            security: None,
            #[cfg(feature = "security")]
            psk: None,
        }
    }

    /// The property that sets [`Self::persistence_directory`].
    pub const PERSISTENCE_DIRECTORY: &'static str = "rustorb.dds.persistence.directory";

    /// The directory of the files of PERSISTENT writers, as
    /// [`Self::persistence_directory`] says.
    pub fn effective_persistence_directory(&self) -> std::path::PathBuf {
        self.persistence_directory
            .clone()
            .or_else(|| std::env::var_os("RUSTORB_DDS_PERSISTENCE_DIR").map(Into::into))
            .unwrap_or_else(|| "rustorb-dds-persistent".into())
    }

    /// Only this host: every socket on the loopback interface.
    pub fn localhost(domain_id: u32) -> Self {
        let mut c = Self::new(domain_id);
        c.udp.interfaces = vec![Ipv4Addr::LOCALHOST];
        c
    }

    /// Takes the PROPERTY of a DomainParticipantQos (DDS Security 1.2,
    /// 7.2.5), as the bindings for other languages give it: the
    /// `dds.sec.*` properties turn on DDS Security with the builtin
    /// plugins (`SecurityConfig::from_properties`); the
    /// `dds.sec.crypto.rtps_psk_*` ones and
    /// `dds.sec.access.rtps_psk_protection_kind` set [`Self::psk`] (alone,
    /// they choose the PSK plugins);
    /// [`Self::PERSISTENCE_DIRECTORY`] sets
    /// [`Self::persistence_directory`]; the others are ignored.
    ///
    /// Fails with [`Error::Security`] when some but not all of the
    /// `dds.sec.auth.*` and `dds.sec.access.*` properties are given, and
    /// with [`Error::Unsupported`] when there are `dds.sec.*` properties
    /// and the feature `security` is off.
    #[cfg_attr(not(feature = "security"), allow(unused_mut))]
    pub fn set_properties<'a>(
        &mut self,
        properties: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<()> {
        let mut sec: Vec<(&str, &str)> = Vec::new();
        for (n, v) in properties {
            if n.starts_with("dds.sec.") || n.starts_with("rustorb.dds.sec.") {
                sec.push((n, v));
            } else if n == Self::PERSISTENCE_DIRECTORY {
                self.persistence_directory = Some(v.into());
            }
        }
        if sec.is_empty() {
            return Ok(());
        }
        #[cfg(feature = "security")]
        {
            let (psk, sec): (Vec<_>, Vec<_>) = sec
                .into_iter()
                .partition(|(n, _)| PskConfig::is_property(n));
            // dds.sec.crypto.symmetric_cipher_algorithm is the default of
            // the PSK algorithm too (10.5.1.1).
            let psk_props = psk
                .iter()
                .copied()
                .chain(sec.iter().copied().filter(|(n, _)| {
                    *n == rustorb_dds_security::psk::DEFAULT_SYMMETRIC_CIPHER_ALGORITHM
                }));
            let psk_config = PskConfig::from_properties(psk_props)
                .map_err(|e| Error::Security(format!("PSK: {e}")))?;
            if psk_config.is_none() && !psk.is_empty() {
                return Err(Error::Security(format!(
                    "PSK: {} is missing",
                    rustorb_dds_security::psk::SECRET_PASSPHRASE
                )));
            }
            let sec: Vec<_> = sec
                .into_iter()
                .filter(|(n, _)| {
                    *n != rustorb_dds_security::psk::DEFAULT_SYMMETRIC_CIPHER_ALGORITHM
                })
                .collect();
            if !sec.is_empty() || psk_config.is_none() {
                self.security =
                    Some(SecurityConfig::try_from_properties(sec).map_err(Error::Security)?);
            }
            if psk_config.is_some() {
                self.psk = psk_config;
            }
            Ok(())
        }
        #[cfg(not(feature = "security"))]
        Err(Error::Unsupported(
            "DDS Security: rustorb-dds was built without the feature `security`",
        ))
    }
}

/// A status change of a reader, with the status, for its listener.
pub(crate) enum ReaderEvent {
    DataAvailable,
    SubscriptionMatched(MatchedStatus),
    LivelinessChanged(LivelinessChangedStatus),
    RequestedDeadlineMissed(DeadlineMissedStatus),
    RequestedIncompatibleQos(IncompatibleQosStatus),
    SampleRejected(SampleRejectedStatus),
    SampleLost(SampleLostStatus),
}

/// A status change of a writer, with the status, for its listener.
pub(crate) enum WriterEvent {
    PublicationMatched(MatchedStatus),
    LivelinessLost(LivelinessLostStatus),
    OfferedDeadlineMissed(DeadlineMissedStatus),
    OfferedIncompatibleQos(IncompatibleQosStatus),
}

/// A reader's listener, with its type erased: it is given the reader's
/// participant and GUID to make a handle of the right type.
pub(crate) type ReaderListener = Arc<dyn Fn(&Arc<Shared>, Guid, ReaderEvent) + Send + Sync>;
/// A writer's listener, with its type erased.
pub(crate) type WriterListener = Arc<dyn Fn(&Arc<Shared>, Guid, WriterEvent) + Send + Sync>;

/// A listener call that [`Shared::flush`] makes after unlocking.
type ListenerCall = Box<dyn FnOnce(&Arc<Shared>)>;

/// Hands a writer's status change to the listener of its publisher or
/// participant.
fn writer_event<L: PublisherListener + ?Sized>(
    l: &L,
    shared: &Arc<Shared>,
    guid: Guid,
    ev: WriterEvent,
) {
    let w = AnyDataWriter {
        shared: shared.clone(),
        guid,
    };
    match ev {
        WriterEvent::PublicationMatched(s) => l.on_publication_matched(&w, s),
        WriterEvent::LivelinessLost(s) => l.on_liveliness_lost(&w, s),
        WriterEvent::OfferedDeadlineMissed(s) => l.on_offered_deadline_missed(&w, s),
        WriterEvent::OfferedIncompatibleQos(s) => l.on_offered_incompatible_qos(&w, s),
    }
}

/// Calls `on_data_on_readers` of the listener of a subscriber or
/// participant.
fn data_on_readers<L: SubscriberListener + ?Sized>(
    l: &L,
    shared: &Arc<Shared>,
    sub: Arc<SubscriberEntity>,
) {
    l.on_data_on_readers(&Subscriber::from_entity(shared.clone(), sub));
}

/// Hands a reader's status change to the listener of its subscriber or
/// participant.
fn reader_event<L: SubscriberListener + ?Sized>(
    l: &L,
    shared: &Arc<Shared>,
    guid: Guid,
    ev: ReaderEvent,
) {
    let r = AnyDataReader {
        shared: shared.clone(),
        guid,
    };
    match ev {
        ReaderEvent::DataAvailable => l.on_data_available(&r),
        ReaderEvent::SubscriptionMatched(s) => l.on_subscription_matched(&r, s),
        ReaderEvent::LivelinessChanged(s) => l.on_liveliness_changed(&r, s),
        ReaderEvent::RequestedDeadlineMissed(s) => l.on_requested_deadline_missed(&r, s),
        ReaderEvent::RequestedIncompatibleQos(s) => l.on_requested_incompatible_qos(&r, s),
        ReaderEvent::SampleRejected(s) => l.on_sample_rejected(&r, s),
        ReaderEvent::SampleLost(s) => l.on_sample_lost(&r, s),
    }
}

/// `StatusInfo_t` flags (DDSI-RTPS 2.5, 9.6.4.9).
const STATUS_DISPOSED: u8 = 0x01;
const STATUS_UNREGISTERED: u8 = 0x02;

pub(crate) struct ReaderState {
    pub(crate) data: EndpointData,
    /// The reliable protocol state, for a RELIABLE reader: it orders the
    /// changes of each remote writer and asks for what is missing.
    pub(crate) rtps: Option<ReliableReader>,
    /// Matched writers, local and remote.
    pub(crate) matched: BTreeSet<Guid>,
    /// For a BEST_EFFORT reader, the changes of each remote writer that
    /// came as DATA_FRAG and are not all in yet (a RELIABLE reader keeps
    /// them in `rtps`).
    pub(crate) fragments: FastMap<Guid, Reassembler>,
    pub(crate) reassembly: ReassemblyLimits,
    /// REQUESTED_INCOMPATIBLE_QOS.
    pub(crate) incompatible: IncompatibleQosStatus,
    /// The liveliness of the matched writers.
    pub(crate) liveliness: FastMap<Guid, WriterLiveliness>,
    /// The LIFESPAN of the matched writers that have one.
    lifespans: FastMap<Guid, Duration>,
    /// LIVELINESS_CHANGED.
    pub(crate) liveliness_changed: LivelinessChangedStatus,
    /// DEADLINE: when each alive instance must next get a sample, and
    /// REQUESTED_DEADLINE_MISSED.
    pub(crate) deadlines: Deadlines,
    /// The samples and the instances.
    pub(crate) samples: ReaderHistory,
    pub(crate) keys: Arc<dyn KeyOps>,
    /// SUBSCRIPTION_MATCHED.
    pub(crate) matched_status: MatchedStatus,
    /// The statuses changed since they were last read or given to the
    /// listener (the StatusChangedFlags, DDS 1.4, 2.2.4.2).
    pub(crate) changes: StatusMask,
    /// The statuses its StatusCondition is sensitive to.
    pub(crate) enabled: StatusMask,
    /// The listener and the statuses it is called for.
    pub(crate) listener: Option<(ReaderListener, StatusMask)>,
    /// The subscriber it was created by.
    pub(crate) subscriber: Option<Arc<SubscriberEntity>>,
    /// The filter of a reader of a content filtered topic: the samples
    /// that do not pass it are dropped as they come.
    pub(crate) filter: Option<ContentFilter>,
    /// The security of the participant, when the reader's topic has its
    /// payloads protected: to decode them.
    #[cfg(feature = "security")]
    pub(crate) payload_security: Option<Arc<Security>>,
    /// The changes whose DATA_FRAGs had their payloads decoded one by one
    /// (other implementations, #140): their samples, once put together,
    /// are not protected as a whole. A change may be put together, then
    /// wait for earlier ones, so it is marked until it comes out of the
    /// reliable reader.
    #[cfg(feature = "security")]
    decoded_fragments: std::collections::HashSet<(Guid, SequenceNumber)>,
    /// The pools of the samples that writers of this host send by
    /// reference, when shared memory is on.
    #[cfg(feature = "shm")]
    pub(crate) pools: Option<Arc<rustorb_rtps::shm::Pools>>,
}

/// What a reader knows of the liveliness of a matched writer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WriterLiveliness {
    kind: LivelinessKind,
    /// `None`: it cannot lose its liveliness (an infinite lease, or an
    /// AUTOMATIC writer of the same participant).
    lease: Option<Duration>,
    last: Instant,
    alive: bool,
}

impl ReaderState {
    fn new(
        data: EndpointData,
        qos: &DataReaderQos,
        keys: Arc<dyn KeyOps>,
        config: &ReaderConfig,
    ) -> Self {
        let rtps = (qos.reliability.kind == ReliabilityKind::Reliable)
            .then(|| ReliableReader::new(data.guid, VENDOR_ID, config.clone()));
        ReaderState {
            data,
            rtps,
            matched: BTreeSet::new(),
            fragments: FastMap::default(),
            reassembly: config.reassembly,
            incompatible: IncompatibleQosStatus::default(),
            liveliness: FastMap::default(),
            lifespans: FastMap::default(),
            liveliness_changed: LivelinessChangedStatus::default(),
            deadlines: Deadlines::new(qos.deadline),
            samples: ReaderHistory::with_limits(qos.history, qos.resource_limits)
                .keyed(keys.keyed()),
            keys,
            matched_status: MatchedStatus::default(),
            changes: StatusMask::NONE,
            enabled: StatusMask::ALL,
            listener: None,
            subscriber: None,
            filter: None,
            #[cfg(feature = "security")]
            payload_security: None,
            #[cfg(feature = "security")]
            decoded_fragments: std::collections::HashSet::new(),
            #[cfg(feature = "shm")]
            pools: None,
        }
    }

    /// Takes a change in; returns the statuses it changed:
    /// DATA_AVAILABLE when a sample was added, SAMPLE_REJECTED and
    /// SAMPLE_LOST.
    fn accept(&mut self, c: Incoming) -> StatusMask {
        if !self.matched.contains(&c.writer) {
            return StatusMask::NONE;
        }
        if let (Some(f), instance::Change::Write(bytes)) = (&self.filter, &c.change) {
            // A sample that cannot be read cannot pass the filter.
            let passes =
                DynamicData::from_payload(f.get_type(), bytes).is_ok_and(|d| f.evaluate(&d));
            if !passes {
                return StatusMask::NONE;
            }
        }
        let h = c.instance;
        let value = matches!(c.change, instance::Change::Write(_));
        let rejected = self.samples.rejected_count();
        let lost = self.samples.lost.total_count;
        let mut changes = StatusMask::NONE;
        if self.samples.accept(c) {
            changes |= StatusMask::DATA_AVAILABLE;
            if value {
                self.deadlines.renew(h, Instant::now());
            }
        }
        if self.samples.rejected_count() != rejected {
            changes |= StatusMask::SAMPLE_REJECTED;
        }
        if self.samples.lost.total_count != lost {
            changes |= StatusMask::SAMPLE_LOST;
        }
        changes
    }

    /// Matches a writer; returns whether it was not matched before.
    fn add_match(&mut self, writer: Guid) -> bool {
        let new = self.matched.insert(writer);
        if new {
            self.matched_status.matched(writer);
        }
        new
    }

    /// Unmatches a writer; returns whether it was matched.
    fn remove_match(&mut self, writer: &Guid) -> bool {
        let was = self.matched.remove(writer);
        if was {
            self.matched_status.unmatched(*writer);
        }
        was
    }

    /// A matched writer is gone (deleted, or unmatched): it is
    /// unmatched, and its instances lose it. Returns the statuses
    /// changed.
    fn writer_removed(&mut self, writer: &Guid) -> StatusMask {
        let mut k = StatusMask::NONE;
        if self.writer_unmatched(writer) {
            k |= StatusMask::LIVELINESS_CHANGED;
        }
        if self.remove_match(writer) {
            k |= StatusMask::SUBSCRIPTION_MATCHED;
            if self.samples.writer_gone(writer) {
                k |= StatusMask::DATA_AVAILABLE;
            }
        }
        k
    }

    /// The status of kind `k`, for the listener: reading it resets its
    /// changes. `None` for a kind a reader does not have.
    fn take_event(&mut self, k: StatusMask) -> Option<ReaderEvent> {
        Some(match k {
            StatusMask::DATA_AVAILABLE => ReaderEvent::DataAvailable,
            StatusMask::SUBSCRIPTION_MATCHED => {
                ReaderEvent::SubscriptionMatched(self.matched_status.take())
            }
            StatusMask::LIVELINESS_CHANGED => {
                ReaderEvent::LivelinessChanged(self.liveliness_changed.take())
            }
            StatusMask::REQUESTED_DEADLINE_MISSED => {
                ReaderEvent::RequestedDeadlineMissed(self.deadlines.missed.take())
            }
            StatusMask::REQUESTED_INCOMPATIBLE_QOS => {
                ReaderEvent::RequestedIncompatibleQos(self.incompatible.take())
            }
            StatusMask::SAMPLE_REJECTED => {
                ReaderEvent::SampleRejected(self.samples.take_rejected_status())
            }
            StatusMask::SAMPLE_LOST => ReaderEvent::SampleLost(self.samples.lost.take()),
            _ => return None,
        })
    }

    /// Notes the LIFESPAN of a matched writer.
    fn writer_lifespan(&mut self, writer: Guid, lifespan: Option<Duration>) {
        match lifespan {
            Some(d) => self.lifespans.insert(writer, d),
            None => self.lifespans.remove(&writer),
        };
    }

    /// Starts tracking the liveliness of a newly matched writer: it is
    /// alive.
    fn writer_matched(
        &mut self,
        writer: Guid,
        kind: LivelinessKind,
        lease: Option<Duration>,
        now: Instant,
    ) -> bool {
        let l = WriterLiveliness {
            kind,
            lease,
            last: now,
            alive: true,
        };
        if self.liveliness.insert(writer, l).is_none() {
            self.liveliness_changed.update(writer, None, Some(true));
            return true;
        }
        false
    }

    /// Stops tracking a writer that is no longer matched; returns whether
    /// LIVELINESS_CHANGED changed.
    fn writer_unmatched(&mut self, writer: &Guid) -> bool {
        match self.liveliness.remove(writer) {
            Some(l) => {
                self.liveliness_changed.update(*writer, Some(l.alive), None);
                true
            }
            None => false,
        }
    }

    /// A matched writer asserted its liveliness; returns whether it was
    /// not alive.
    fn writer_asserted(&mut self, writer: &Guid, now: Instant) -> bool {
        if let Some(l) = self.liveliness.get_mut(writer) {
            l.last = now;
            if !l.alive {
                l.alive = true;
                self.liveliness_changed
                    .update(*writer, Some(false), Some(true));
                return true;
            }
        }
        false
    }

    /// Writers whose lease passed become not alive, and the instances
    /// they alone wrote lose their writers; deadlines missed are counted.
    /// Returns the statuses changed.
    fn check(&mut self, now: Instant) -> StatusMask {
        let mut changes = StatusMask::NONE;
        let lost: Vec<Guid> = self
            .liveliness
            .iter()
            .filter(|(_, l)| l.alive && l.lease.is_some_and(|d| now > l.last + d))
            .map(|(g, _)| *g)
            .collect();
        for g in lost {
            self.liveliness.get_mut(&g).expect("listed above").alive = false;
            self.liveliness_changed.update(g, Some(true), Some(false));
            changes |= StatusMask::LIVELINESS_CHANGED;
            if self.samples.writer_lost(&g) {
                changes |= StatusMask::DATA_AVAILABLE;
            }
        }
        let samples = &self.samples;
        if self.deadlines.check(now, |h| samples.is_expected(h)) {
            changes |= StatusMask::REQUESTED_DEADLINE_MISSED;
        }
        self.samples.expire(now);
        changes
    }

    /// Reads a change received from a remote writer: its instance from
    /// the in-line key hash, or else from the value or the key payload,
    /// and what it does to the instance. `None` when it cannot be placed.
    fn incoming(&mut self, c: Change) -> Option<Incoming> {
        let mut key_hash = None;
        let mut status = 0u8;
        let mut related_sample_identity = None;
        if let Some(q) = &c.inline_qos {
            for p in &q.parameters {
                if p.id == pid::RELATED_SAMPLE_IDENTITY {
                    related_sample_identity = SampleIdentity::from_bytes(
                        &p.value,
                        q.endianness().unwrap_or(Endianness::NATIVE),
                    )
                    .ok();
                } else if p.id == pid::KEY_HASH && p.value.len() >= 16 {
                    key_hash = Some(InstanceHandle(p.value[..16].try_into().expect("16 octets")));
                } else if p.id == pid::STATUS_INFO && p.value.len() >= 4 {
                    // An octet array: the flags are in the last octet.
                    status = p.value[3];
                }
            }
        }
        let lifecycle = status & (STATUS_DISPOSED | STATUS_UNREGISTERED) != 0;
        #[allow(unused_mut)]
        let mut payload = c.payload;
        #[cfg(feature = "security")]
        let whole = self.decoded_fragments.is_empty() || {
            let key = (c.writer, c.sequence_number);
            let decoded = self.decoded_fragments.remove(&key);
            // Marks of earlier changes of the writer that never came out
            // (given up, or replaced by a GAP) are not needed any more.
            self.decoded_fragments
                .retain(|(w, sn)| *w != c.writer || *sn > c.sequence_number);
            !decoded
        };
        #[cfg(feature = "security")]
        if let (Some(sec), Some(p)) = (&self.payload_security, payload.as_mut())
            && whole
        {
            p.bytes = sec.decode_payload(&c.writer, &p.bytes)?.into();
        }
        if let Some(p) = payload.as_mut() {
            drop_missing_padding(&mut p.bytes);
        }
        // The payload of a lifecycle change (a key) stays to find its
        // instance; a value's octets move into the change uncopied.
        let change = if lifecycle {
            instance::Change::Lifecycle {
                disposed: status & STATUS_DISPOSED != 0,
                unregistered: status & STATUS_UNREGISTERED != 0,
            }
        } else {
            match payload.take() {
                #[cfg(feature = "shm")]
                Some(p)
                    if p.kind == PayloadKind::Data && rustorb_rtps::shm::is_reference(&p.bytes) =>
                {
                    // A sample in a writer's pool: unreadable once the
                    // pool is gone.
                    instance::Change::Write(instance::Payload::Loaned(
                        self.pools.as_ref()?.resolve(&p.bytes)?,
                    ))
                }
                Some(p) if p.kind == PayloadKind::Data => {
                    instance::Change::Write(instance::Payload::Owned(p.bytes))
                }
                _ => return None,
            }
        };
        let instance = if !self.keys.keyed() {
            InstanceHandle::KEYLESS
        } else if let Some(h) = key_hash {
            h
        } else {
            match (&change, &payload) {
                (instance::Change::Write(v), _) => self.keys.instance_of_value(v)?,
                (_, Some(p)) => self
                    .samples
                    .last_values()
                    .find(|(_, v)| self.keys.key_matches(&p.bytes, v))
                    .map(|(h, _)| h)?,
                _ => return None,
            }
        };
        Some(Incoming {
            writer: c.writer,
            sequence_number: c.sequence_number,
            source_timestamp: c.timestamp,
            related_sample_identity,
            expires: expiry(
                self.lifespans.get(&c.writer).copied(),
                c.timestamp,
                Instant::now(),
            ),
            instance,
            change,
        })
    }
}

/// When a sample written at `timestamp` by a writer with `lifespan`
/// expires (DDS 1.4, 2.2.3.16: the source timestamp plus the lifespan),
/// on the clock of `now`. Without a source timestamp, the lifespan counts
/// from `now`. `None` without a lifespan.
fn expiry(lifespan: Option<Duration>, timestamp: Option<Time>, now: Instant) -> Option<Instant> {
    let lifespan = lifespan?;
    let secs = |t: Time| f64::from(t.seconds) + f64::from(t.fraction) / 4_294_967_296.0;
    let age = timestamp.map_or(0.0, |t| (secs(Time::now()) - secs(t)).max(0.0));
    let left = (lifespan.as_secs_f64() - age).max(0.0);
    now.checked_add(Duration::try_from_secs_f64(left).unwrap_or(Duration::MAX))
        .or(Some(now + Duration::from_secs(u32::MAX.into())))
}

/// Clears the padding count of an encapsulation (DDS-XTypes 1.3,
/// 7.6.3.1.2: the last two bits of the options) when the payload does not
/// have the octets it counts. OpenDDS 3.31 counts the octets that pad its
/// data to a multiple of 4, but leaves them out of a DATA that ends the
/// message; read as counted, the data would lose its last octets.
fn drop_missing_padding(bytes: &mut Octets) {
    if bytes.len() > 4 && bytes[3] & 3 != 0 && !(bytes.len() - 4).is_multiple_of(4) {
        let mut v = std::mem::take(bytes).into_vec();
        v[3] &= !3;
        *bytes = v.into();
    }
}

/// How many of the newest samples a writer sent by reference it holds on
/// to after they leave its history, for the readers that have yet to
/// take them up (a best-effort writer's history keeps none).
#[cfg(feature = "shm")]
const LOANS_KEPT: usize = 8;

/// The octets a reliable KEEP_ALL writer may have sent that its readers
/// have yet to acknowledge before `write` waits for them (at most
/// `max_blocking_time`, and then writes anyway): more come in faster
/// than a reader's socket holds, and what it drops is sent again (#112).
const MAX_UNACKNOWLEDGED: usize = 2 * 1024 * 1024;

/// The configuration of a local writer's RTPS writer: a reliable
/// KEEP_ALL writer whose history holds at most `n` samples (or `n` of an
/// instance) asks for acknowledgments at least every `n / 2` samples, so
/// that they come back before the history is full and `write` waits.
fn writer_config(config: &WriterConfig, qos: &DataWriterQos) -> WriterConfig {
    let mut c = config.clone();
    if qos.reliability.kind == ReliabilityKind::Reliable && qos.history == History::KeepAll {
        let limits = qos.resource_limits;
        if let Some(n) = [limits.max_samples, limits.max_samples_per_instance]
            .into_iter()
            .flatten()
            .min()
        {
            c.acknowledgment_batch = c.acknowledgment_batch.min((n as u64 / 2).max(1));
        }
    }
    c
}

/// How many times `write` tries the participant's lock, with a short
/// spin between tries (about 10 µs in all), before it sleeps on it.
const SPIN_FOR_LOCK: u32 = 400;

/// The most slots of a writer's pool.
#[cfg(feature = "shm")]
const MAX_POOL_SLOTS: usize = 256;

/// The most octets of a writer's pool, unless KEEP_LAST 1 needs more.
#[cfg(feature = "shm")]
const MAX_POOL_OCTETS: usize = 64 << 20;

/// The vendor id that OpenDDS sends.
const OPENDDS: VendorId = VendorId([0x01, 0x03]);

/// The vendor id that RustDDS sends.
const RUSTDDS: VendorId = VendorId([0x01, 0x12]);
const EPROSIMA: VendorId = VendorId([0x01, 0x0f]);

/// Whether a participant of this vendor protects the payload of each
/// DATA_FRAG on its own rather than the whole sample before it is split,
/// with DDS Security (#140). The specification does not say which
/// (DDSSEC13-50). Cyclone DDS 0.10 and Fast DDS 2.11 protect each
/// DATA_FRAG; rustorb-dds up to 0.4 protected the whole sample, and still
/// does so with itself.
#[cfg(feature = "security")]
fn protects_each_data_frag(vendor: VendorId) -> bool {
    vendor != VENDOR_ID
}

/// An instance a writer has registered.
#[derive(Debug)]
pub(crate) struct WriterInstance {
    /// Its changes still in the history, oldest first.
    changes: VecDeque<SequenceNumber>,
    /// Its key payload (the key holder in XCDR1, `CDR_LE`), from the
    /// first value written, for the readers that need one with a
    /// dispose or an unregister.
    key: Option<Vec<u8>>,
}

/// What a writer does to an instance.
#[derive(Debug)]
pub(crate) enum WriteOp {
    /// `write`: a value payload, and the sample it answers (sent in-line
    /// as `PID_RELATED_SAMPLE_IDENTITY`).
    /// The third is the only reader to send it to, if any.
    Value(instance::Payload, Option<SampleIdentity>, Option<Guid>),
    /// `dispose` and/or `unregister_instance`.
    Lifecycle { dispose: bool, unregister: bool },
}

pub(crate) struct WriterState {
    pub(crate) data: EndpointData,
    pub(crate) qos: DataWriterQos,
    keyed: bool,
    /// The topic type's key operations.
    keys: Arc<dyn KeyOps>,
    /// The history and the remote readers. Local readers get each sample
    /// directly when it is written.
    pub(crate) rtps: ReliableWriter,
    /// Matched readers, local and remote.
    pub(crate) matched: BTreeSet<Guid>,
    /// The registered instances.
    pub(crate) instances: BTreeMap<InstanceHandle, WriterInstance>,
    /// The instance of each change in the history.
    change_instance: FastMap<SequenceNumber, InstanceHandle>,
    /// OFFERED_INCOMPATIBLE_QOS.
    pub(crate) incompatible: IncompatibleQosStatus,
    /// When it last asserted its liveliness.
    last_asserted: Instant,
    /// Whether its liveliness is not lost.
    alive: bool,
    /// LIVELINESS_LOST.
    pub(crate) liveliness_lost: LivelinessLostStatus,
    /// DEADLINE: when each registered instance must next be written, and
    /// OFFERED_DEADLINE_MISSED.
    pub(crate) deadlines: Deadlines,
    /// LIFESPAN: when each sample in the history expires.
    expiries: BTreeSet<(Instant, SequenceNumber)>,
    /// PUBLICATION_MATCHED.
    pub(crate) matched_status: MatchedStatus,
    /// The statuses changed since they were last read or given to the
    /// listener.
    pub(crate) changes: StatusMask,
    /// The statuses its StatusCondition is sensitive to.
    pub(crate) enabled: StatusMask,
    /// The listener and the statuses it is called for.
    pub(crate) listener: Option<(WriterListener, StatusMask)>,
    /// The publisher it was created by.
    pub(crate) publisher: Option<Arc<PublisherEntity>>,
    /// Encodes the payloads, when the topic has them protected.
    #[cfg(feature = "security")]
    pub(crate) payload_encoder: Option<Arc<rustorb_dds_security::crypto::Encoder>>,
    /// The instances whose last change is a dispose.
    disposed: BTreeSet<InstanceHandle>,
    /// Whether the writer was deleted, and the participant keeps it for
    /// its TRANSIENT or PERSISTENT samples.
    orphan: bool,
    /// When an orphan writer drops the instances it disposed
    /// (`service_cleanup_delay`).
    cleanup_at: Option<Instant>,
    /// The file of a PERSISTENT writer.
    store: Option<Store>,
    /// The pool of the samples it loans, once one is loaned.
    #[cfg(feature = "shm")]
    pool: Option<Arc<rustorb_rtps::shm::Pool>>,
    /// The loaned samples sent by reference, oldest first: each is held
    /// while its change is in the history, or is among the newest
    /// [`LOANS_KEPT`] (for the readers that have yet to take it up).
    #[cfg(feature = "shm")]
    loans: VecDeque<(SequenceNumber, rustorb_rtps::shm::PoolLoan)>,
    /// The changes in the history as the file keeps them, for a
    /// PERSISTENT writer.
    persisted: BTreeMap<SequenceNumber, Record>,
    /// Whether the changes added are taken up from the file, not new.
    restoring: bool,
}

impl WriterState {
    /// Matches a reader; returns whether it was not matched before.
    fn add_match(&mut self, reader: Guid) -> bool {
        let new = self.matched.insert(reader);
        if new {
            self.matched_status.matched(reader);
        }
        new
    }

    /// Unmatches a reader; returns whether it was matched.
    fn remove_match(&mut self, reader: &Guid) -> bool {
        let was = self.matched.remove(reader);
        if was {
            self.matched_status.unmatched(*reader);
        }
        was
    }

    /// The status of kind `k`, for the listener: reading it resets its
    /// changes.
    fn take_event(&mut self, k: StatusMask) -> Option<WriterEvent> {
        Some(match k {
            StatusMask::PUBLICATION_MATCHED => {
                WriterEvent::PublicationMatched(self.matched_status.take())
            }
            StatusMask::LIVELINESS_LOST => WriterEvent::LivelinessLost(self.liveliness_lost.take()),
            StatusMask::OFFERED_DEADLINE_MISSED => {
                WriterEvent::OfferedDeadlineMissed(self.deadlines.missed.take())
            }
            StatusMask::OFFERED_INCOMPATIBLE_QOS => {
                WriterEvent::OfferedIncompatibleQos(self.incompatible.take())
            }
            _ => return None,
        })
    }

    /// The lease within which a reader takes the writer as alive, as a
    /// local reader sees it: an AUTOMATIC writer of the same participant
    /// is always alive.
    fn local_lease(&self) -> Option<Duration> {
        match self.qos.liveliness.kind {
            LivelinessKind::Automatic => None,
            _ => self.qos.liveliness.lease_duration,
        }
    }

    /// The liveliness of the writer is lost when its lease passes without
    /// an assertion; deadlines missed are counted. Returns the statuses
    /// changed.
    fn check(&mut self, now: Instant) -> StatusMask {
        let mut changes = StatusMask::NONE;
        if let Some(lease) = self.local_lease()
            && self.alive
            && now > self.last_asserted + lease
        {
            self.alive = false;
            self.liveliness_lost.add();
            changes |= StatusMask::LIVELINESS_LOST;
        }
        let instances = &self.instances;
        if self.deadlines.check(now, |h| instances.contains_key(h)) {
            changes |= StatusMask::OFFERED_DEADLINE_MISSED;
        }
        if self.cleanup_at.is_some_and(|t| now >= t) {
            self.cleanup_at = None;
            self.clean_up();
        }
        // LIFESPAN: the samples expired leave the history, so that they
        // are not sent again, nor to a reader that comes later.
        while let Some((t, sn)) = self.expiries.first().copied()
            && t <= now
        {
            self.expiries.pop_first();
            self.rtps.remove_change(sn);
        }
        changes
    }

    /// Drops the changes of the instances disposed, past the
    /// `service_cleanup_delay` of an orphan writer (DDS 1.4, 2.2.3.4).
    fn clean_up(&mut self) {
        let disposed = std::mem::take(&mut self.disposed);
        let sns: Vec<SequenceNumber> = self
            .change_instance
            .iter()
            .filter(|(_, h)| disposed.contains(h))
            .map(|(sn, _)| *sn)
            .collect();
        for sn in sns {
            self.rtps.remove_change(sn);
        }
        for h in &disposed {
            self.instances.remove(h);
        }
        self.trim();
    }

    /// Leaves the writer, deleted, to the participant: it keeps the
    /// samples that its DURABILITY_SERVICE allows, and goes on sending
    /// them to the readers that match it.
    fn orphan(&mut self, now: Instant) {
        self.orphan = true;
        self.listener = None;
        self.publisher = None;
        let ds = self.qos.durability_service;
        self.qos.history = ds.history;
        self.qos.resource_limits = ds.resource_limits;
        self.deadlines = Deadlines::new(None);
        // A delay too long for an `Instant` is never.
        self.cleanup_at = now.checked_add(ds.service_cleanup_delay);
        self.trim();
    }

    /// Takes up the changes kept in the file of a PERSISTENT writer.
    fn restore(&mut self, records: Vec<Record>) {
        self.restoring = true;
        for r in records {
            let op = match r.value {
                Some(v) => WriteOp::Value(v.into(), None, None),
                None => WriteOp::Lifecycle {
                    dispose: r.dispose,
                    unregister: r.unregister,
                },
            };
            if self.add(r.instance, op, r.timestamp, false, false).is_ok() {
                self.trim();
            }
        }
        self.restoring = false;
        self.compact();
    }

    /// Writes the file of a PERSISTENT writer anew from its history.
    fn compact(&mut self) {
        if let Some(store) = &mut self.store {
            let _ = store.rewrite(self.persisted.values());
        }
    }

    /// The changes of an instance still in the history.
    fn instance_changes(&mut self, h: &InstanceHandle) -> usize {
        let Some(i) = self.instances.get_mut(h) else {
            return 0;
        };
        let rtps = &self.rtps;
        i.changes.retain(|sn| rtps.contains(*sn));
        i.changes.len()
    }

    /// Whether the history has no room for one more change of instance
    /// `h`, so that a write must wait: a reliable KEEP_ALL writer at
    /// `max_samples` or `max_samples_per_instance`.
    fn is_full(&mut self, h: &InstanceHandle) -> bool {
        if self.qos.reliability.kind != ReliabilityKind::Reliable
            || self.qos.history != History::KeepAll
        {
            return false;
        }
        let limits = self.qos.resource_limits;
        limits
            .max_samples
            .is_some_and(|m| self.rtps.len() >= m.max(1))
            || limits
                .max_samples_per_instance
                .is_some_and(|m| self.instance_changes(h) >= m.max(1))
    }

    /// Whether a reliable KEEP_ALL writer has more octets unacknowledged
    /// than [`MAX_UNACKNOWLEDGED`]: `write` then waits a while for
    /// acknowledgments, but writes after `max_blocking_time` anyway.
    fn is_congested(&self) -> bool {
        self.qos.reliability.kind == ReliabilityKind::Reliable
            && self.qos.history == History::KeepAll
            && self.rtps.unacknowledged_octets_reach(MAX_UNACKNOWLEDGED)
    }

    fn transient_local(&self) -> bool {
        self.qos.durability >= DurabilityKind::TransientLocal
    }

    /// Drops what the history no longer needs: changes every reader has,
    /// unless the writer is TRANSIENT_LOCAL and keeps them for later
    /// readers, and those beyond the KEEP_LAST depth of their instance.
    ///
    /// An orphan writer also keeps to the RESOURCE_LIMITS of its
    /// DURABILITY_SERVICE, dropping the oldest changes (and instances)
    /// beyond them.
    fn trim(&mut self) {
        if !self.transient_local() {
            self.rtps.remove_acknowledged();
        }
        let mut depth = match self.qos.history {
            History::KeepLast(d) => Some(d.max(1)),
            History::KeepAll => None,
        };
        let limits = self.orphan.then_some(self.qos.resource_limits);
        if let Some(m) = limits.and_then(|l| l.max_samples_per_instance) {
            depth = Some(depth.map_or(m, |d| d.min(m)).max(1));
        }
        if let Some(depth) = depth {
            let handles: Vec<InstanceHandle> = self.instances.keys().copied().collect();
            for h in handles {
                while self.instance_changes(&h) > depth {
                    let i = self.instances.get_mut(&h).expect("listed above");
                    if let Some(sn) = i.changes.pop_front() {
                        self.rtps.remove_change(sn);
                    }
                }
            }
        }
        if let Some(m) = limits.and_then(|l| l.max_instances) {
            while self.instances.len() > m {
                // The instance changed longest ago.
                let rtps = &self.rtps;
                let Some(h) = self
                    .instances
                    .iter_mut()
                    .map(|(h, i)| {
                        i.changes.retain(|sn| rtps.contains(*sn));
                        (*h, i.changes.back().copied())
                    })
                    .min_by_key(|(_, sn)| *sn)
                    .map(|(h, _)| h)
                else {
                    break;
                };
                if let Some(i) = self.instances.remove(&h) {
                    for sn in i.changes {
                        self.rtps.remove_change(sn);
                    }
                }
            }
        }
        if let Some(m) = limits.and_then(|l| l.max_samples) {
            while self.rtps.len() > m.max(1) {
                if self.rtps.remove_oldest().is_none() {
                    break;
                }
            }
        }
        let rtps = &self.rtps;
        // Every change of the history has an entry (`add`): only when
        // there are more entries than changes are some stale (#173).
        if self.change_instance.len() > rtps.len() {
            self.change_instance.retain(|sn, _| rtps.contains(*sn));
        }
        #[cfg(feature = "shm")]
        {
            let old = self.loans.len().saturating_sub(LOANS_KEPT);
            let mut i = 0;
            self.loans.retain(|(sn, _)| {
                i += 1;
                i > old || rtps.contains(*sn)
            });
        }
        if self.store.is_some() {
            self.persisted.retain(|sn, _| rtps.contains(*sn));
            let records = self.store.as_ref().map_or(0, Store::records);
            if records > 2 * self.persisted.len() + 64 {
                self.compact();
            }
        }
    }

    /// Registers an instance, if it is not already.
    fn register(&mut self, h: InstanceHandle) -> Result<()> {
        if self.instances.contains_key(&h) {
            return Ok(());
        }
        if self
            .qos
            .resource_limits
            .max_instances
            .is_some_and(|m| self.instances.len() >= m)
        {
            return Err(Error::OutOfResources);
        }
        self.instances.insert(
            h,
            WriterInstance {
                changes: VecDeque::new(),
                key: None,
            },
        );
        Ok(())
    }

    /// Adds a change for instance `h` to the history, registering the
    /// instance or unregistering it as `op` says. Returns the change for
    /// the local readers.
    ///
    /// A loaned sample goes by reference if `by_reference`, else copied.
    fn add(
        &mut self,
        h: InstanceHandle,
        op: WriteOp,
        timestamp: Time,
        key_payload: bool,
        #[allow(unused_variables)] by_reference: bool,
    ) -> Result<(SequenceNumber, instance::Change)> {
        let unregister = matches!(
            op,
            WriteOp::Lifecycle {
                unregister: true,
                ..
            }
        );
        if !self.instances.contains_key(&h) {
            if unregister {
                return Err(Error::PreconditionNotMet);
            }
            self.register(h)?;
        }
        let restoring = self.restoring;
        let record = self.store.as_mut().map(|store| {
            let (value, dispose) = match &op {
                WriteOp::Value(v, ..) => (Some(v.to_vec()), false),
                WriteOp::Lifecycle { dispose, .. } => (None, *dispose),
            };
            let r = Record {
                instance: h,
                timestamp,
                value,
                dispose,
                unregister,
            };
            if restoring {
                Ok(r)
            } else {
                store.append(&r).map(|()| r)
            }
        });
        let record = record.transpose()?;
        match &op {
            WriteOp::Value(..) => {
                self.disposed.remove(&h);
            }
            WriteOp::Lifecycle { dispose: true, .. } => {
                self.disposed.insert(h);
            }
            WriteOp::Lifecycle { .. } => {}
        }
        let mut q = ParameterList::new();
        if self.keyed {
            q.push(Parameter::new(pid::KEY_HASH, h.0));
        }
        let mut directed = None;
        #[cfg(feature = "shm")]
        let mut lent = None;
        let (payload, change) = match op {
            WriteOp::Value(v, related, to) => {
                directed = to;
                if self.keyed {
                    let inst = self.instances.get_mut(&h).expect("registered above");
                    if inst.key.is_none() {
                        inst.key = self.keys.key_payload(&v);
                    }
                }
                if let Some(id) = related {
                    // In the byte order the message is sent in.
                    q.push(Parameter::new(
                        pid::RELATED_SAMPLE_IDENTITY,
                        id.to_bytes(Endianness::NATIVE),
                    ));
                }
                #[cfg(feature = "shm")]
                if let instance::Payload::Loaned(l) = &v
                    && by_reference
                {
                    lent = Some(l.clone());
                }
                let bytes = || -> Octets {
                    #[cfg(feature = "security")]
                    if let Some(e) = &self.payload_encoder {
                        return e.encode_payload(&v).into();
                    }
                    match &v {
                        // Shared with the local readers, not copied.
                        instance::Payload::Owned(o) => o.clone(),
                        #[cfg(feature = "shm")]
                        instance::Payload::Loaned(l) => l.bytes().into(),
                    }
                };
                #[cfg(feature = "shm")]
                let bytes = match &lent {
                    Some(l) => l.reference().into(),
                    None => bytes(),
                };
                #[cfg(not(feature = "shm"))]
                let bytes = bytes();
                (
                    Some(SerializedPayload {
                        kind: PayloadKind::Data,
                        bytes,
                    }),
                    instance::Change::Write(v),
                )
            }
            WriteOp::Lifecycle {
                dispose,
                unregister,
            } => {
                let mut flags = 0;
                if dispose {
                    flags |= STATUS_DISPOSED;
                }
                if unregister {
                    flags |= STATUS_UNREGISTERED;
                }
                q.push(Parameter::new(pid::STATUS_INFO, [0, 0, 0, flags]));
                // The key hash tells the instance. Fast DDS 2.11.2 takes
                // the wrong instance for a DATA with a key payload, even
                // with the key hash inline, while Cyclone DDS 0.10.4
                // accepts either; OpenDDS 3.31 needs the key payload. So
                // it goes only when `key_payload` asks for it.
                let key = if key_payload && self.keyed {
                    self.instances.get(&h).and_then(|i| i.key.clone())
                } else {
                    None
                };
                (
                    key.map(|bytes| SerializedPayload {
                        kind: PayloadKind::Key,
                        bytes: bytes.into(),
                    }),
                    instance::Change::Lifecycle {
                        disposed: dispose,
                        unregistered: unregister,
                    },
                )
            }
        };
        // Cyclone DDS 0.10 drops a DATA with in-line QoS but no key hash,
        // even on a keyless topic (whose key hash is zero): a keyless
        // writer sends it whenever it sends in-line QoS.
        if !self.keyed && !q.parameters.is_empty() {
            q.parameters.insert(0, Parameter::new(pid::KEY_HASH, h.0));
        }
        let inline_qos = (!q.parameters.is_empty()).then_some(q);
        if matches!(change, instance::Change::Write(_)) {
            self.deadlines.renew(h, Instant::now());
        } else {
            // Disposed or unregistered: no more updates are due.
            self.deadlines.remove(&h);
        }
        let sn = self
            .rtps
            .add_change_at(inline_qos, payload, Some(timestamp));
        if let Some(r) = directed {
            self.rtps.direct(sn, r);
        }
        self.change_instance.insert(sn, h);
        if matches!(change, instance::Change::Write(_))
            && let Some(t) = expiry(self.qos.lifespan, Some(timestamp), Instant::now())
        {
            self.expiries.insert((t, sn));
        }
        #[cfg(feature = "shm")]
        if let Some(l) = lent {
            self.loans.push_back((sn, l));
        }
        if let Some(r) = record {
            self.persisted.insert(sn, r);
        }
        if unregister {
            self.instances.remove(&h);
        } else {
            self.instances
                .get_mut(&h)
                .expect("registered above")
                .changes
                .push_back(sn);
        }
        Ok((sn, change))
    }
}

pub(crate) struct Inner {
    spdp: Spdp,
    pub(crate) sedp: Sedp,
    wlp: Wlp,
    /// The secure liveliness endpoints, under DDS Security liveliness
    /// protection.
    wlp_secure: Option<Wlp>,
    /// The DCPSParticipantsSecure endpoints, under DDS Security
    /// discovery protection.
    spdp_secure: Option<SpdpSecure>,
    typelookup: TypeLookup,
    /// The TypeObjects asked for, and the participant asked: each is
    /// asked for once from each participant.
    type_requests: HashSet<(TypeIdentifier, GuidPrefix)>,
    /// The COMPLETE types whose dependencies were asked for, and of whom.
    dependency_requests: HashSet<(TypeIdentifier, GuidPrefix)>,
    /// How many TypeObjects came by TypeLookup.
    learnt_types: usize,
    /// When to write the next automatic liveliness message, while there
    /// are AUTOMATIC writers with a finite lease.
    next_automatic: Option<Instant>,
    /// A MANUAL_BY_PARTICIPANT writer asserted its liveliness since the
    /// last manual liveliness message.
    manual_pending: bool,
    /// The earliest time for the next manual liveliness message.
    next_manual: Instant,
    /// Where PERSISTENT writers keep their files.
    persistence_directory: std::path::PathBuf,
    writer_config: WriterConfig,
    reader_config: ReaderConfig,
    next_entity: u32,
    /// The transport's own unicast addresses, to choose which of a remote
    /// endpoint's unicast locators to send to (`select_unicast`).
    local_addresses: Vec<Ipv4Addr>,
    pub(crate) writers: FastMap<Guid, WriterState>,
    pub(crate) readers: FastMap<Guid, ReaderState>,
    deleted: bool,
    /// Status changes of local writers and readers, for
    /// [`Shared::flush`] to hand to their listeners, or else to mark as
    /// changed for their StatusConditions.
    pending: Vec<(Guid, StatusMask)>,
    /// Set when what is known of the other participants' endpoints
    /// changed: `Shared::flush` then triggers the discovery condition.
    discovery_changed: Arc<AtomicBool>,
    /// The TypeObjects of the registered types, by type name.
    types: HashMap<String, TypeObjects>,
    /// The registered types, by type name, for content filters.
    dynamic_types: HashMap<String, DynamicType>,
    /// INCONSISTENT_TOPIC, by topic name.
    pub(crate) inconsistent_topics: HashMap<String, InconsistentTopicStatus>,
    /// The topics whose INCONSISTENT_TOPIC changed, for [`Shared::flush`].
    pending_topics: Vec<String>,
    /// The listeners of the topics, by topic name.
    pub(crate) topic_listeners: HashMap<String, (Arc<dyn TopicListener>, StatusMask)>,
    /// The participant's listener.
    pub(crate) listener: Option<(Arc<dyn DomainParticipantListener>, StatusMask)>,
    /// DDS Security, when it is on.
    #[cfg(feature = "security")]
    pub(crate) security: Option<Arc<Security>>,
}

/// Writes a liveliness message on the plain and the secure endpoints.
fn assert_wlp(wlp: &mut Wlp, secure: &mut Option<Wlp>, kind: [u8; 4]) {
    wlp.assert_liveliness(kind);
    if let Some(w) = secure.as_mut() {
        w.assert_liveliness(kind);
    }
}

/// The shortest interval between two liveliness messages of a kind.
const MIN_LIVELINESS_PERIOD: Duration = Duration::from_millis(10);

impl Inner {
    /// Announces a local writer, on the secure SEDP endpoints if its
    /// topic has discovery protection.
    fn sedp_add_writer(&mut self, data: EndpointData) -> Vec<SedpEvent> {
        #[cfg(feature = "security")]
        if self
            .security
            .as_ref()
            .is_some_and(|s| s.topic_discovery_protected(&data.topic_name))
        {
            return self.sedp.add_writer_secure(data);
        }
        self.sedp.add_writer(data)
    }

    /// Announces a local reader, like [`Self::sedp_add_writer`].
    fn sedp_add_reader(&mut self, data: EndpointData) -> Vec<SedpEvent> {
        #[cfg(feature = "security")]
        if self
            .security
            .as_ref()
            .is_some_and(|s| s.topic_discovery_protected(&data.topic_name))
        {
            return self.sedp.add_reader_secure(data);
        }
        self.sedp.add_reader(data)
    }

    /// Notes that the statuses `k` of the local writer or reader `g`
    /// changed.
    fn changed(&mut self, g: Guid, k: StatusMask) {
        if !k.is_empty() {
            self.pending.push((g, k));
        }
    }

    /// A local writer asserted its liveliness, by writing or with
    /// `assert_liveliness`. For a MANUAL_BY_PARTICIPANT writer, that
    /// asserts every such writer of the participant (DDS 1.4, 2.2.3.11).
    fn local_writer_asserted(&mut self, writer: Guid, now: Instant) {
        let Some(kind) = self.writers.get(&writer).map(|w| w.qos.liveliness.kind) else {
            return;
        };
        if kind == LivelinessKind::ManualByParticipant {
            self.participant_asserted(now);
        } else {
            self.local_asserted(writer, now);
        }
    }

    /// The participant asserted its liveliness: its MANUAL_BY_PARTICIPANT
    /// writers are alive, and the others are told with a manual
    /// liveliness message (DDSI-RTPS 2.5, 8.4.13.5).
    fn participant_asserted(&mut self, now: Instant) {
        let guids: Vec<Guid> = self
            .writers
            .iter()
            .filter(|(_, w)| w.qos.liveliness.kind == LivelinessKind::ManualByParticipant)
            .map(|(g, _)| *g)
            .collect();
        if !guids.is_empty() {
            self.manual_pending = true;
        }
        for g in guids {
            self.local_asserted(g, now);
        }
    }

    fn local_asserted(&mut self, writer: Guid, now: Instant) {
        if let Some(w) = self.writers.get_mut(&writer) {
            w.last_asserted = now;
            w.alive = true;
        }
        self.remote_writer_asserted(&writer, now);
    }

    /// A writer asserted its liveliness, as seen by the local readers.
    fn remote_writer_asserted(&mut self, writer: &Guid, now: Instant) {
        for (g, r) in self.readers.iter_mut() {
            if r.writer_asserted(writer, now) {
                self.pending.push((*g, StatusMask::LIVELINESS_CHANGED));
            }
        }
    }

    /// A liveliness message from another participant: an automatic one
    /// asserts its AUTOMATIC writers, a manual one those and its
    /// MANUAL_BY_PARTICIPANT writers.
    fn remote_participant_asserted(&mut self, prefix: GuidPrefix, kind: [u8; 4], now: Instant) {
        let manual = kind == wlp::kind::MANUAL_LIVELINESS_UPDATE;
        for (rg, r) in self.readers.iter_mut() {
            let guids: Vec<Guid> = r
                .liveliness
                .iter()
                .filter(|(g, l)| {
                    g.prefix == prefix
                        && (l.kind == LivelinessKind::Automatic
                            || (manual && l.kind == LivelinessKind::ManualByParticipant))
                })
                .map(|(g, _)| *g)
                .collect();
            for g in guids {
                if r.writer_asserted(&g, now) {
                    self.pending.push((*rg, StatusMask::LIVELINESS_CHANGED));
                }
            }
        }
    }

    /// Liveliness and deadlines: leases that passed, deadlines missed,
    /// and the liveliness messages due (DDSI-RTPS 2.5, 8.7.2.2.3).
    fn check_timers(&mut self, now: Instant) {
        for (g, w) in self.writers.iter_mut() {
            let k = w.check(now);
            if !k.is_empty() {
                self.pending.push((*g, k));
            }
        }
        for (g, r) in self.readers.iter_mut() {
            let k = r.check(now);
            if !k.is_empty() {
                self.pending.push((*g, k));
            }
        }
        let min_lease = |kind: LivelinessKind| {
            self.writers
                .values()
                .filter(|w| w.qos.liveliness.kind == kind)
                .filter_map(|w| w.qos.liveliness.lease_duration)
                .min()
        };
        // AUTOMATIC: a message at a rate faster than the shortest lease.
        match min_lease(LivelinessKind::Automatic) {
            None => self.next_automatic = None,
            Some(lease) => {
                if self.next_automatic.is_none_or(|t| t <= now) {
                    assert_wlp(
                        &mut self.wlp,
                        &mut self.wlp_secure,
                        wlp::kind::AUTOMATIC_LIVELINESS_UPDATE,
                    );
                    self.next_automatic = Some(now + (lease / 3).max(MIN_LIVELINESS_PERIOD));
                }
            }
        }
        // MANUAL_BY_PARTICIPANT: a message when some writer asserted,
        // at most once a third of the shortest lease.
        if self.manual_pending && now >= self.next_manual {
            self.manual_pending = false;
            assert_wlp(
                &mut self.wlp,
                &mut self.wlp_secure,
                wlp::kind::MANUAL_LIVELINESS_UPDATE,
            );
            let period = min_lease(LivelinessKind::ManualByParticipant)
                .map_or(Duration::from_secs(1), |l| l / 3);
            self.next_manual = now + period.max(MIN_LIVELINESS_PERIOD);
        }
    }
}

/// What the participant handle and its entities share with the thread.
pub(crate) struct Shared {
    /// The `Arc` this is in, to hand to listeners.
    this: Weak<Shared>,
    /// The WaitSets that have a condition of this participant attached,
    /// to wake when a status changes.
    pub(crate) waitsets: Mutex<Vec<Weak<Waker>>>,
    pub(crate) transport: UdpTransport,
    /// The shared memory transport, if it is on.
    #[cfg(feature = "shm")]
    shm: Option<rustorb_rtps::shm::ShmTransport>,
    pub(crate) prefix: GuidPrefix,
    domain_id: u32,
    inner: Mutex<Inner>,
    /// Set under the lock when the endpoints discovered changed.
    discovery_changed: Arc<AtomicBool>,
    /// The condition triggered then
    /// ([`DomainParticipant::set_discovery_condition`]).
    discovery: Mutex<Option<GuardCondition>>,
    /// [`ParticipantConfig::type_information`].
    announce_type_information: bool,
    /// Signalled when a reader gets data.
    pub(crate) data_arrived: Condvar,
    /// Signalled when a writer's readers acknowledge changes or go away.
    pub(crate) acknowledged: Condvar,
    stop: AtomicBool,
    drop_one_in: Option<u32>,
    /// DDS Security, when it is on.
    #[cfg(feature = "security")]
    pub(crate) security: Option<Arc<Security>>,
    /// The protection of RTPS messages with a pre-shared key, when it is
    /// on.
    #[cfg(feature = "security")]
    pub(crate) psk: Option<Arc<PskProtection>>,
    /// The state of the generator that picks the datagrams to drop.
    drop_state: AtomicU64,
}

/// When a wait of `timeout` from now ends. A timeout too long to add to
/// the clock (`Duration::MAX`, the "infinite" of a caller) ends some
/// thirty years from now.
pub(crate) fn deadline_after(timeout: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(timeout)
        .unwrap_or_else(|| now + Duration::from_secs(1 << 30))
}

impl Shared {
    /// Sends a message to one destination, given by its locators:
    /// through shared memory if the peer has a locator of it that can be
    /// used, else to its other locators. Whether some send went, and the
    /// last error.
    /// Sends `out` (made with the lock held, sent without it), then hands
    /// out the status changes noted ([`Self::flush`]).
    pub(crate) fn send_all(&self, out: Vec<Outgoing>) {
        for o in out {
            let _ = self.send(&o.bytes, &o.locators);
            rustorb_rtps::pool::messages().put(o.bytes);
        }
        self.flush();
    }

    pub(crate) fn send(&self, bytes: &[u8], locators: &[Locator]) -> (bool, Option<io::Error>) {
        #[cfg(feature = "security")]
        let encoded;
        #[cfg(feature = "security")]
        let bytes: &[u8] = match &self.security {
            Some(sec) => match sec.encode(bytes) {
                Some(b) => {
                    encoded = b;
                    &encoded
                }
                None => return (false, None),
            },
            None => bytes,
        };
        // What the participant key ("authenticated participant exchanged
        // key") did not protect, the pre-shared key does (9.4.2.4).
        #[cfg(feature = "security")]
        let psk_encoded;
        #[cfg(feature = "security")]
        let bytes: &[u8] = match &self.psk {
            Some(psk) if rustorb_dds_security::crypto::message_prefix_flags(bytes).is_none() => {
                match psk.encode(bytes) {
                    Ok(b) => {
                        psk_encoded = b;
                        &psk_encoded
                    }
                    Err(_) => return (false, None),
                }
            }
            _ => bytes,
        };
        let mut sent = false;
        let mut last_err = None;
        #[cfg(feature = "shm")]
        if let Some(shm) = &self.shm {
            for l in shm.select(locators) {
                let r = if l.kind == Locator::KIND_SHM {
                    shm.send(bytes, l)
                } else {
                    self.transport.send(bytes, l)
                };
                match r {
                    Ok(()) => sent = true,
                    // The peer's ring is full: the message is lost on the
                    // way, as a datagram can be (docs/shm.md), and not an
                    // error of the write.
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => sent = true,
                    Err(e) => last_err = Some(e),
                }
            }
            return (sent, last_err);
        }
        for l in locators.iter().filter(|l| l.kind != Locator::KIND_SHM) {
            match self.transport.send(bytes, l) {
                Ok(()) => sent = true,
                Err(e) => last_err = Some(e),
            }
        }
        (sent, last_err)
    }

    /// The vendor of a discovered participant.
    pub(crate) fn vendor_of(&self, prefix: &GuidPrefix) -> Option<VendorId> {
        self.lock_any()
            .spdp
            .participant(prefix)
            .map(|p| p.vendor_id)
    }

    pub(crate) fn lock(&self) -> Result<MutexGuard<'_, Inner>> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.deleted {
            return Err(Error::AlreadyDeleted);
        }
        Ok(g)
    }

    /// Like [`Self::lock`], but spins a few microseconds for the lock
    /// before sleeping on it. A writer that writes as fast as it can
    /// meets the lock held by the receiving thread for an ACKNACK about
    /// once every `acknowledgment_batch` samples; sleeping and being woken
    /// costs both threads more than the wait (#173).
    fn lock_spinning(&self) -> Result<MutexGuard<'_, Inner>> {
        static SPIN: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        let spins = *SPIN.get_or_init(|| {
            // Spinning on one CPU only delays the holder.
            match std::thread::available_parallelism() {
                Ok(n) if n.get() > 1 => SPIN_FOR_LOCK,
                _ => 0,
            }
        });
        for i in 0..spins {
            match self.inner.try_lock() {
                Ok(g) => {
                    if g.deleted {
                        return Err(Error::AlreadyDeleted);
                    }
                    return Ok(g);
                }
                Err(std::sync::TryLockError::Poisoned(e)) => {
                    let g = e.into_inner();
                    if g.deleted {
                        return Err(Error::AlreadyDeleted);
                    }
                    return Ok(g);
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    for _ in 0..(1 << i.min(4)) {
                        std::hint::spin_loop();
                    }
                }
            }
        }
        self.lock()
    }

    /// Hands the status changes noted since the last call to the
    /// listeners that take them, and marks the others as changed (DDS
    /// 1.4, 2.2.4.2.1); then wakes the threads waiting for data and the
    /// WaitSets. Called without the lock held, after each change.
    ///
    /// A listener runs on the thread that made the change (the
    /// participant's thread, or the one that wrote), without the lock: it
    /// may call any operation, but should be quick.
    pub(crate) fn flush(&self) {
        if self.discovery_changed.swap(false, Ordering::Relaxed) {
            let c = self
                .discovery
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(c) = c {
                c.set_trigger_value(true);
            }
        }
        let mut calls: Vec<ListenerCall> = Vec::new();
        let mut any = false;
        {
            let mut g = self.lock_any();
            let inner = &mut *g;
            if inner.pending.is_empty() && inner.pending_topics.is_empty() {
                return;
            }
            let participant = inner.listener.clone();
            let participant_for = |bit: StatusMask| {
                participant
                    .as_ref()
                    .filter(|(_, m)| m.contains(bit))
                    .map(|(l, _)| l.clone())
            };
            // The subscribers whose on_data_on_readers is called.
            let mut on_readers: Vec<Arc<SubscriberEntity>> = Vec::new();
            for (guid, k) in std::mem::take(&mut inner.pending) {
                any = true;
                for bit in k.bits() {
                    if let Some(w) = inner.writers.get_mut(&guid) {
                        let own = w
                            .listener
                            .as_ref()
                            .filter(|(_, m)| m.contains(bit))
                            .map(|(l, _)| l.clone());
                        if let Some(l) = own
                            && let Some(ev) = w.take_event(bit)
                        {
                            w.changes = w.changes & !bit;
                            calls.push(Box::new(move |s| l(s, guid, ev)));
                            continue;
                        }
                        let group = w.publisher.as_ref().and_then(|p| p.listener_for(bit));
                        let call: Option<ListenerCall> = if let Some(l) = group {
                            w.take_event(bit).map(|ev| -> ListenerCall {
                                Box::new(move |s| writer_event(&*l, s, guid, ev))
                            })
                        } else if let Some(l) = participant_for(bit) {
                            w.take_event(bit).map(|ev| -> ListenerCall {
                                Box::new(move |s| writer_event(&*l, s, guid, ev))
                            })
                        } else {
                            None
                        };
                        match call {
                            Some(c) => {
                                w.changes = w.changes & !bit;
                                calls.push(c);
                            }
                            None => w.changes |= bit,
                        }
                    } else if let Some(r) = inner.readers.get_mut(&guid) {
                        if bit == StatusMask::DATA_AVAILABLE {
                            // 2.2.4.3.2: DATA_ON_READERS first, on the
                            // subscriber's listener, else the
                            // participant's. The reader keeps
                            // DATA_AVAILABLE.
                            let on = StatusMask::DATA_ON_READERS;
                            if let Some(sub) = r.subscriber.clone() {
                                let call: Option<ListenerCall> =
                                    match (sub.listener_for(on), participant_for(on)) {
                                        (Some(l), _) => {
                                            let sub = sub.clone();
                                            Some(Box::new(move |s| data_on_readers(&*l, s, sub)))
                                        }
                                        (None, Some(l)) => {
                                            let sub = sub.clone();
                                            Some(Box::new(move |s| data_on_readers(&*l, s, sub)))
                                        }
                                        (None, None) => None,
                                    };
                                if let Some(c) = call {
                                    r.changes |= bit;
                                    if !on_readers.iter().any(|s| Arc::ptr_eq(s, &sub)) {
                                        on_readers.push(sub);
                                        calls.push(c);
                                    }
                                    continue;
                                }
                            }
                        }
                        let own = r
                            .listener
                            .as_ref()
                            .filter(|(_, m)| m.contains(bit))
                            .map(|(l, _)| l.clone());
                        if let Some(l) = own
                            && let Some(ev) = r.take_event(bit)
                        {
                            r.changes = r.changes & !bit;
                            calls.push(Box::new(move |s| l(s, guid, ev)));
                            continue;
                        }
                        let group = r.subscriber.as_ref().and_then(|p| p.listener_for(bit));
                        let call: Option<ListenerCall> = if let Some(l) = group {
                            r.take_event(bit).map(|ev| -> ListenerCall {
                                Box::new(move |s| reader_event(&*l, s, guid, ev))
                            })
                        } else if let Some(l) = participant_for(bit) {
                            r.take_event(bit).map(|ev| -> ListenerCall {
                                Box::new(move |s| reader_event(&*l, s, guid, ev))
                            })
                        } else {
                            None
                        };
                        match call {
                            Some(c) => {
                                r.changes = r.changes & !bit;
                                calls.push(c);
                            }
                            None => r.changes |= bit,
                        }
                    }
                }
            }
            let bit = StatusMask::INCONSISTENT_TOPIC;
            for topic in std::mem::take(&mut inner.pending_topics) {
                let own = inner
                    .topic_listeners
                    .get(&topic)
                    .filter(|(_, m)| m.contains(bit))
                    .map(|(l, _)| l.clone());
                let status = |inner: &mut Inner| {
                    inner
                        .inconsistent_topics
                        .get_mut(&topic)
                        .map(|s| s.take())
                        .unwrap_or_default()
                };
                if let Some(l) = own {
                    let status = status(inner);
                    calls.push(Box::new(move |_| l.on_inconsistent_topic(&topic, status)));
                } else if let Some(l) = participant_for(bit) {
                    let status = status(inner);
                    calls.push(Box::new(move |_| l.on_inconsistent_topic(&topic, status)));
                }
            }
        }
        if any {
            self.data_arrived.notify_all();
            self.wake_waitsets();
        }
        if calls.is_empty() {
            return;
        }
        if let Some(this) = self.this.upgrade() {
            for c in calls {
                c(&this);
            }
        }
    }

    /// Calls the listeners of the readers of `subscriber` that have
    /// DATA_AVAILABLE (`notify_datareaders`, DDS 1.4, 2.2.2.5.2.8): their
    /// own listeners, if they take it.
    pub(crate) fn notify_datareaders(&self, subscriber: &Arc<SubscriberEntity>) {
        let bit = StatusMask::DATA_AVAILABLE;
        let mut calls: Vec<ListenerCall> = Vec::new();
        {
            let mut g = self.lock_any();
            for (guid, r) in g.readers.iter_mut() {
                let mine = r
                    .subscriber
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, subscriber));
                if !mine || !r.changes.contains(bit) {
                    continue;
                }
                let own = r
                    .listener
                    .as_ref()
                    .filter(|(_, m)| m.contains(bit))
                    .map(|(l, _)| l.clone());
                if let Some(l) = own {
                    r.changes = r.changes & !bit;
                    let guid = *guid;
                    calls.push(Box::new(move |s| l(s, guid, ReaderEvent::DataAvailable)));
                }
            }
        }
        if let Some(this) = self.this.upgrade() {
            for c in calls {
                c(&this);
            }
        }
    }

    /// Wakes the WaitSets attached to some condition of the participant,
    /// to check their conditions again.
    pub(crate) fn wake_waitsets(&self) {
        let mut w = self.waitsets.lock().unwrap_or_else(|e| e.into_inner());
        w.retain(|w| match w.upgrade() {
            Some(w) => {
                w.wake();
                true
            }
            None => false,
        });
    }

    /// Like [`Shared::lock`], for clean-up that runs even after the
    /// participant is deleted.
    pub(crate) fn lock_any(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether to drop a received user datagram, for
    /// [`ParticipantConfig::drop_one_in`]. A fixed pattern would line up
    /// with the peer's (one datagram for new data, one for a repair, say)
    /// and drop the same kind every time, so this draws from xorshift64.
    fn should_drop(&self) -> bool {
        let Some(n) = self.drop_one_in else {
            return false;
        };
        let mut x = self.drop_state.load(Ordering::Relaxed);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.drop_state.store(x, Ordering::Relaxed);
        x.is_multiple_of(u64::from(n))
    }

    pub(crate) fn new_guid(&self, kind: u8) -> Result<Guid> {
        let mut g = self.lock()?;
        let n = g.next_entity;
        if n >= 1 << 24 {
            return Err(Error::OutOfResources);
        }
        g.next_entity += 1;
        let key = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        Ok(Guid::new(self.prefix, EntityId::user(key, kind)))
    }

    /// The TypeInformation of a registered type, for an endpoint to
    /// announce: none when the participant announces none
    /// ([`ParticipantConfig::type_information`]).
    pub(crate) fn type_information(
        &self,
        type_name: &str,
    ) -> Result<Option<rustorb_xtypes::type_object::TypeInformation>> {
        if !self.announce_type_information {
            return Ok(None);
        }
        Ok(self
            .lock()?
            .types
            .get(type_name)
            .map(|o| o.information.clone()))
    }

    /// Adds a local writer: announces it, and matches it with the local
    /// readers.
    pub(crate) fn add_writer(
        &self,
        #[allow(unused_mut)] mut data: EndpointData,
        qos: DataWriterQos,
        keys: Arc<dyn KeyOps>,
        listener: Option<(WriterListener, StatusMask)>,
        publisher: Arc<PublisherEntity>,
    ) -> Result<()> {
        {
            let mut g = self.lock()?;
            let inner = &mut *g;
            let guid = data.guid;
            let now = Instant::now();
            #[cfg(feature = "security")]
            let payload_encoder = match &inner.security {
                Some(sec) => sec.local_endpoint(&mut data, true)?,
                None => None,
            };
            let rtps =
                ReliableWriter::new(guid, VENDOR_ID, writer_config(&inner.writer_config, &qos));
            let liveliness_kind = qos.liveliness.kind;
            let deadline = qos.deadline;
            let lifespan = qos.lifespan;
            let mut w = WriterState {
                data: data.clone(),
                qos,
                keyed: keys.keyed(),
                keys,
                rtps,
                matched: BTreeSet::new(),
                instances: BTreeMap::new(),
                change_instance: FastMap::default(),
                incompatible: IncompatibleQosStatus::default(),
                last_asserted: now,
                alive: true,
                liveliness_lost: LivelinessLostStatus::default(),
                deadlines: Deadlines::new(deadline),
                expiries: BTreeSet::new(),
                matched_status: MatchedStatus::default(),
                changes: StatusMask::NONE,
                enabled: StatusMask::ALL,
                listener,
                publisher: Some(publisher),
                #[cfg(feature = "security")]
                payload_encoder,
                disposed: BTreeSet::new(),
                orphan: false,
                cleanup_at: None,
                store: None,
                #[cfg(feature = "shm")]
                pool: None,
                #[cfg(feature = "shm")]
                loans: VecDeque::new(),
                persisted: BTreeMap::new(),
                restoring: false,
            };
            if w.qos.durability == DurabilityKind::Persistent {
                let (store, records) = Store::open(
                    &inner.persistence_directory,
                    &data.topic_name,
                    &data.type_name,
                )?;
                w.store = Some(store);
                w.restore(records);
            }
            let lease = w.local_lease();
            let mut changes = StatusMask::NONE;
            for (rg, r) in inner.readers.iter_mut() {
                match match_endpoints(&data, &r.data, inner.sedp.registry()) {
                    Match::Matched => {
                        w.add_match(*rg);
                        changes |= StatusMask::PUBLICATION_MATCHED;
                        let mut k = StatusMask::NONE;
                        if r.add_match(guid) {
                            k |= StatusMask::SUBSCRIPTION_MATCHED;
                        }
                        if r.writer_matched(guid, liveliness_kind, lease, now) {
                            k |= StatusMask::LIVELINESS_CHANGED;
                        }
                        r.writer_lifespan(guid, lifespan);
                        // What a PERSISTENT writer took up from its file.
                        if w.transient_local()
                            && r.data.durability >= DurabilityKind::TransientLocal
                        {
                            let kept: Vec<Change> = w
                                .rtps
                                .changes()
                                .filter(|c| w.rtps.is_for(c.sequence_number, rg))
                                .cloned()
                                .collect();
                            for c in kept {
                                if let Some(c) = r.incoming(c) {
                                    k |= r.accept(c);
                                }
                            }
                        }
                        inner.pending.push((*rg, k));
                    }
                    Match::Incompatible(policies) => {
                        w.incompatible.add(&policies);
                        changes |= StatusMask::OFFERED_INCOMPATIBLE_QOS;
                        r.incompatible.add(&policies);
                        inner
                            .pending
                            .push((*rg, StatusMask::REQUESTED_INCOMPATIBLE_QOS));
                    }
                    // Local types are all known, and a local pair counts
                    // only once remote endpoints are found (DDS 1.4,
                    // 2.2.4.1: INCONSISTENT_TOPIC is about other
                    // participants).
                    Match::Inconsistent | Match::Unresolved(_) | Match::Unrelated => {}
                }
            }
            inner.writers.insert(guid, w);
            inner.changed(guid, changes);
            let events = inner.sedp_add_writer(data);
            apply_sedp_events(inner, events, now);
        }
        self.flush();
        Ok(())
    }

    /// Adds a local reader: announces it, and matches it with the local
    /// writers.
    pub(crate) fn add_reader(
        &self,
        #[allow(unused_mut)] mut data: EndpointData,
        qos: DataReaderQos,
        keys: Arc<dyn KeyOps>,
        listener: Option<(ReaderListener, StatusMask)>,
        filter: Option<ContentFilter>,
        subscriber: Arc<SubscriberEntity>,
    ) -> Result<()> {
        {
            let mut g = self.lock()?;
            let inner = &mut *g;
            let guid = data.guid;
            let now = Instant::now();
            #[cfg(feature = "security")]
            if let Some(sec) = &inner.security {
                sec.local_endpoint(&mut data, false)?;
            }
            let mut r = ReaderState::new(data.clone(), &qos, keys, &inner.reader_config);
            #[cfg(feature = "shm")]
            {
                r.pools = self.shm.as_ref().map(|s| s.pools());
            }
            #[cfg(feature = "security")]
            {
                r.payload_security = inner
                    .security
                    .clone()
                    .filter(|s| s.payload_protected(&data.topic_name));
            }
            r.listener = listener;
            r.subscriber = Some(subscriber);
            r.filter = filter;
            let mut changes = StatusMask::NONE;
            // What TRANSIENT_LOCAL writers kept, for a TRANSIENT_LOCAL
            // reader.
            let mut kept = Vec::new();
            for (wg, w) in inner.writers.iter_mut() {
                match match_endpoints(&w.data, &data, inner.sedp.registry()) {
                    Match::Matched => {
                        r.add_match(*wg);
                        changes |= StatusMask::SUBSCRIPTION_MATCHED;
                        if r.writer_matched(*wg, w.qos.liveliness.kind, w.local_lease(), now) {
                            changes |= StatusMask::LIVELINESS_CHANGED;
                        }
                        r.writer_lifespan(*wg, w.qos.lifespan);
                        if w.add_match(guid) {
                            inner.pending.push((*wg, StatusMask::PUBLICATION_MATCHED));
                        }
                        if w.transient_local() && qos.durability >= DurabilityKind::TransientLocal {
                            kept.extend(
                                w.rtps
                                    .changes()
                                    .filter(|c| w.rtps.is_for(c.sequence_number, &guid))
                                    .cloned(),
                            );
                        }
                    }
                    Match::Incompatible(policies) => {
                        r.incompatible.add(&policies);
                        changes |= StatusMask::REQUESTED_INCOMPATIBLE_QOS;
                        w.incompatible.add(&policies);
                        inner
                            .pending
                            .push((*wg, StatusMask::OFFERED_INCOMPATIBLE_QOS));
                    }
                    Match::Inconsistent | Match::Unresolved(_) | Match::Unrelated => {}
                }
            }
            for c in kept {
                if let Some(c) = r.incoming(c) {
                    changes |= r.accept(c);
                }
            }
            inner.readers.insert(guid, r);
            inner.changed(guid, changes);
            let events = inner.sedp_add_reader(data);
            apply_sedp_events(inner, events, now);
        }
        self.flush();
        Ok(())
    }

    /// The registered type named `type_name`.
    pub(crate) fn dynamic_type(&self, type_name: &str) -> Result<Option<DynamicType>> {
        Ok(self.lock()?.dynamic_types.get(type_name).cloned())
    }

    /// Changes the expression parameters of the filters of the readers
    /// `readers`, and announces them (DDSI-RTPS 2.5, 8.7.3.1: as for a
    /// change of QoS). Readers that are gone are skipped.
    pub(crate) fn set_filter_parameters(
        &self,
        readers: &[Guid],
        parameters: &[String],
    ) -> Result<()> {
        {
            let mut g = self.lock()?;
            let inner = &mut *g;
            let now = Instant::now();
            for guid in readers {
                let Some(r) = inner.readers.get_mut(guid) else {
                    continue;
                };
                if let Some(f) = &mut r.filter {
                    f.set_parameters(parameters)?;
                }
                if let Some(cf) = &mut r.data.content_filter {
                    cf.expression_parameters = parameters.to_vec();
                }
                let data = r.data.clone();
                let events = inner.sedp_add_reader(data);
                apply_sedp_events(inner, events, now);
            }
        }
        self.flush();
        Ok(())
    }

    /// Gives the reader `guid` another content filter, or none, and
    /// announces it. See
    /// [`DataReader::set_content_filter`](crate::DataReader::set_content_filter).
    pub(crate) fn set_reader_filter(
        &self,
        guid: &Guid,
        filter: Option<(&str, &[String])>,
    ) -> Result<()> {
        {
            let mut g = self.lock()?;
            let inner = &mut *g;
            let now = Instant::now();
            let r = inner.readers.get(guid).ok_or(Error::AlreadyDeleted)?;
            let new = match filter {
                None => None,
                Some((expression, parameters)) => {
                    let ty = inner
                        .dynamic_types
                        .get(&r.data.type_name)
                        .ok_or(Error::PreconditionNotMet)?;
                    let f = ContentFilter::new(ty, expression, parameters)?;
                    let name = match &r.data.content_filter {
                        Some(c) => c.content_filtered_topic_name.clone(),
                        None => format!("{}_filtered", r.data.topic_name),
                    };
                    let property = rustorb_rtps::sedp::ContentFilterProperty {
                        content_filtered_topic_name: name,
                        related_topic_name: r.data.topic_name.clone(),
                        filter_class_name: rustorb_xtypes::dynamic::filter::DDSSQL.to_owned(),
                        filter_expression: expression.to_owned(),
                        expression_parameters: parameters.to_vec(),
                    };
                    Some((f, property))
                }
            };
            let r = inner.readers.get_mut(guid).ok_or(Error::AlreadyDeleted)?;
            let (f, property) = new.unzip();
            r.filter = f;
            r.data.content_filter = property;
            let data = r.data.clone();
            let events = inner.sedp_add_reader(data);
            apply_sedp_events(inner, events, now);
        }
        self.flush();
        Ok(())
    }

    /// The filter expression and the expression parameters of the
    /// reader `guid`, when it filters.
    pub(crate) fn reader_filter(&self, guid: &Guid) -> Result<Option<(String, Vec<String>)>> {
        let g = self.lock()?;
        let r = g.readers.get(guid).ok_or(Error::AlreadyDeleted)?;
        Ok(r.filter
            .as_ref()
            .map(|f| (f.expression().to_owned(), f.parameters().to_vec())))
    }

    /// Deletes a local writer. Deleting a writer unregisters its
    /// instances (DDS 1.4, 2.2.3.21), disposing them too when
    /// `autodispose_unregistered_instances` is set; then its readers lose
    /// it.
    ///
    /// A TRANSIENT or PERSISTENT writer is not unregistered nor removed:
    /// the participant keeps it, with its samples, until it is deleted
    /// itself (DDS 1.4, 2.2.3.4).
    pub(crate) fn remove_writer(&self, guid: &Guid) {
        let orphaned = {
            let mut g = self.lock_any();
            let deleted = g.deleted;
            match g.writers.get_mut(guid) {
                Some(w)
                    if !deleted && !w.orphan && w.qos.durability >= DurabilityKind::Transient =>
                {
                    let listener = w.listener.take();
                    w.orphan(Instant::now());
                    Some(listener)
                }
                _ => None,
            }
        };
        if orphaned.is_some() {
            // Its listener goes with no lock held (#117).
            drop(orphaned);
            return;
        }
        let handles: Vec<InstanceHandle> = {
            let g = self.lock_any();
            match g.writers.get(guid) {
                Some(w) if !g.deleted => w.instances.keys().copied().collect(),
                _ => Vec::new(),
            }
        };
        for h in handles {
            let _ = self.write(
                *guid,
                h,
                WriteOp::Lifecycle {
                    dispose: self.autodispose_of(guid),
                    unregister: true,
                },
                Time::now(),
            );
        }
        // Dropped with no lock held, as in `remove_reader`.
        let removed;
        {
            let mut g = self.lock_any();
            let inner = &mut *g;
            #[cfg(feature = "security")]
            if let Some(sec) = &inner.security {
                sec.remove_local_endpoint(guid);
            }
            removed = inner.writers.remove(guid);
            if removed.is_none() {
                return;
            }
            for (rg, r) in inner.readers.iter_mut() {
                let k = r.writer_removed(guid);
                if !k.is_empty() {
                    inner.pending.push((*rg, k));
                }
            }
            if !inner.deleted {
                inner.sedp.remove_writer(guid);
            }
        }
        self.flush();
        drop(removed);
    }

    /// Registers an instance of a local writer, as a write would.
    pub(crate) fn register_instance(&self, writer: &Guid, h: InstanceHandle) -> Result<()> {
        let mut g = self.lock()?;
        let Some(w) = g.writers.get_mut(writer) else {
            return Ok(());
        };
        w.register(h)
    }

    pub(crate) fn autodispose_of(&self, writer: &Guid) -> bool {
        self.lock_any().writers.get(writer).is_some_and(|w| {
            w.qos
                .writer_data_lifecycle
                .autodispose_unregistered_instances
        })
    }

    pub(crate) fn remove_reader(&self, guid: &Guid) {
        // Dropped with no lock held: its listener may hold an entity of
        // this participant, whose drop takes the lock (#117).
        let mut removed;
        let mut acks = Vec::new();
        {
            let mut g = self.lock_any();
            let inner = &mut *g;
            removed = inner.readers.remove(guid);
            let Some(r) = removed.as_mut() else {
                return;
            };
            // A reliable reader acknowledges what came before it goes, as
            // when its participant is deleted: a writer that waits for
            // acknowledgments is not left waiting for it.
            if let Some(rtps) = r.rtps.as_mut() {
                acks = rtps.acknowledge_now(Instant::now());
            }
            #[cfg(feature = "security")]
            if let Some(sec) = &inner.security {
                sec.remove_local_endpoint(guid);
            }
            for (wg, w) in inner.writers.iter_mut() {
                if w.remove_match(guid) {
                    inner.pending.push((*wg, StatusMask::PUBLICATION_MATCHED));
                }
            }
            if !inner.deleted {
                inner.sedp.remove_reader(guid);
            }
        }
        for o in acks {
            let _ = self.send(&o.bytes, &o.locators);
        }
        self.acknowledged.notify_all();
        self.flush();
        drop(removed);
    }

    /// Writes a change of instance `h` from a local writer (a value, a
    /// dispose or an unregister): delivers it to the matched local
    /// readers, adds it to the writer's history and sends it to the
    /// matched remote readers.
    ///
    /// A reliable KEEP_ALL writer whose history is full waits up to
    /// `max_blocking_time` for its readers to acknowledge changes.
    pub(crate) fn write(
        &self,
        writer: Guid,
        h: InstanceHandle,
        op: WriteOp,
        timestamp: Time,
    ) -> Result<SequenceNumber> {
        let out;
        let notify;
        let (related, directed) = match &op {
            WriteOp::Value(_, r, d) => (*r, *d),
            WriteOp::Lifecycle { .. } => (None, None),
        };
        let sn;
        {
            let mut g = self.lock_spinning()?;
            let Some(blocking) = g
                .writers
                .get(&writer)
                .map(|w| w.qos.reliability.max_blocking_time)
            else {
                return Err(Error::AlreadyDeleted);
            };
            let deadline = crate::participant::deadline_after(blocking);
            let mut asked = false;
            loop {
                let Some(w) = g.writers.get_mut(&writer) else {
                    return Err(Error::AlreadyDeleted);
                };
                let full = w.is_full(&h);
                let now = Instant::now();
                if !full && (now >= deadline || !w.is_congested()) {
                    break;
                }
                if now >= deadline {
                    return Err(Error::Timeout);
                }
                if !asked {
                    // Full: what frees it are acknowledgments.
                    asked = true;
                    g = self.request_acknowledgment(g, &writer);
                    if g.deleted {
                        return Err(Error::AlreadyDeleted);
                    }
                    continue;
                }
                g = match self.acknowledged.wait_timeout(g, deadline - now) {
                    Ok((g, _)) => g,
                    Err(e) => e.into_inner().0,
                };
                if g.deleted {
                    return Err(Error::AlreadyDeleted);
                }
            }
            let inner = &mut *g;
            let w = inner.writers.get_mut(&writer).expect("checked above");
            let change;
            // A dispose or an unregister carries the key payload when an
            // OpenDDS reader is matched (see `WriterState::add`).
            let key_payload = matches!(op, WriteOp::Lifecycle { .. })
                && w.matched.iter().any(|r| {
                    inner
                        .spdp
                        .participant(&r.prefix)
                        .is_some_and(|p| p.vendor_id == OPENDDS)
                });
            #[cfg(feature = "shm")]
            let by_reference = matches!(&op, WriteOp::Value(p, ..) if p.is_loaned())
                && self.by_reference(inner, &writer);
            #[cfg(not(feature = "shm"))]
            let by_reference = false;
            let w = inner.writers.get_mut(&writer).expect("checked above");
            (sn, change) = w.add(h, op, timestamp, key_payload, by_reference)?;
            let now = Instant::now();
            out = w.rtps.poll(now);
            w.trim();
            inner.local_writer_asserted(writer, now);
            let w = inner.writers.get_mut(&writer).expect("checked above");
            let matched: Vec<Guid> = w.matched.iter().copied().collect();
            let expires = expiry(w.qos.lifespan, Some(timestamp), now);
            for r in matched {
                if r.prefix != self.prefix || directed.is_some_and(|d| d != r) {
                    continue;
                }
                if let Some(st) = inner.readers.get_mut(&r) {
                    let c = Incoming {
                        writer,
                        sequence_number: sn,
                        source_timestamp: Some(timestamp),
                        related_sample_identity: related,
                        expires,
                        instance: h,
                        change: change.clone(),
                    };
                    let k = st.accept(c);
                    inner.changed(r, k);
                }
            }
            // Nothing for `flush` to hand over: its lock is not taken
            // again, as the receiving thread may hold it (#173).
            notify = !inner.pending.is_empty() || !inner.pending_topics.is_empty();
        }
        if notify || self.discovery_changed.load(Ordering::Relaxed) {
            self.flush();
        }
        // A datagram that cannot be sent now is like one lost on the way:
        // a reliable reader gets it repaired, a best-effort one does not.
        // The write fails only when nothing could be sent at all.
        let mut last_err = None;
        let mut sent = false;
        for o in out {
            let (ok, err) = self.send(&o.bytes, &o.locators);
            sent |= ok;
            if err.is_some() {
                last_err = err;
            }
            // For the next messages written (#150).
            rustorb_rtps::pool::messages().put(o.bytes);
        }
        match last_err {
            Some(e) if !sent => Err(e.into()),
            _ => Ok(sn),
        }
    }

    /// Whether local writer `writer`, which matches a reader, sends its
    /// loaned samples by reference (see `by_reference`).
    #[cfg(feature = "shm")]
    pub(crate) fn sends_by_reference(&self, writer: &Guid) -> bool {
        let g = self.lock_any();
        g.writers.get(writer).is_some_and(|w| !w.matched.is_empty())
            && self.by_reference(&g, writer)
    }

    /// Whether local writer `writer` sends its loaned samples by
    /// reference: when every reader it matches is of this participant or
    /// reached by shared memory, the writer is VOLATILE (no late joiner
    /// needs one) and DDS Security is off.
    #[cfg(feature = "shm")]
    fn by_reference(&self, inner: &Inner, writer: &Guid) -> bool {
        let (Some(shm), Some(w)) = (&self.shm, inner.writers.get(writer)) else {
            return false;
        };
        #[cfg(feature = "security")]
        if self.security.is_some() || self.psk.is_some() {
            return false;
        }
        w.qos.durability == DurabilityKind::Volatile
            && w.matched.iter().all(|r| {
                // Only rustorb-dds has shared memory locators.
                r.prefix == self.prefix
                    || w.rtps
                        .reader_destination(r)
                        .is_some_and(|l| shm.reaches(&l))
            })
    }

    /// A slot of `pool` for a reliable `writer` whose slots are all
    /// held: it waits up to `max_blocking_time` for its readers to
    /// acknowledge and drop samples, as a KEEP_ALL `write` waits for room
    /// in its history, rather than fall back to the heap at once (#112).
    #[cfg(feature = "shm")]
    pub(crate) fn wait_for_slot(
        &self,
        writer: &Guid,
        pool: &Arc<rustorb_rtps::shm::Pool>,
    ) -> Option<rustorb_rtps::shm::PoolSlot> {
        let g = self.lock().ok()?;
        let w = g.writers.get(writer)?;
        if w.qos.reliability.kind != ReliabilityKind::Reliable {
            return None;
        }
        let deadline = crate::participant::deadline_after(w.qos.reliability.max_blocking_time);
        drop(self.request_acknowledgment(g, writer));
        loop {
            // Readers in other processes free slots with no word to this
            // one: look again shortly.
            std::thread::sleep(Duration::from_micros(20));
            if let Some(s) = pool.acquire() {
                return Some(s);
            }
            if Instant::now() >= deadline {
                return None;
            }
        }
    }

    /// The pool of local writer `writer` for samples of up to `size`
    /// octets, made on first use (with slots of `size`, or of `room` if
    /// larger): `None` without shared memory, or with DDS Security on
    /// (whose samples stay out of files that other processes can map).
    #[cfg(feature = "shm")]
    pub(crate) fn writer_pool(
        &self,
        writer: &Guid,
        size: usize,
        room: usize,
    ) -> Result<Option<Arc<rustorb_rtps::shm::Pool>>> {
        let Some(shm) = &self.shm else {
            return Ok(None);
        };
        #[cfg(feature = "security")]
        if self.security.is_some() || self.psk.is_some() {
            return Ok(None);
        }
        let mut g = self.lock()?;
        let w = g.writers.get_mut(writer).ok_or(Error::AlreadyDeleted)?;
        if let Some(p) = &w.pool
            && p.slot_size() >= size
        {
            return Ok(Some(p.clone()));
        }
        // Room for the history, the readers' samples and the newest
        // loans kept.
        let slots = match w.qos.history {
            History::KeepLast(d) => 2 * d.max(1) + 2 * LOANS_KEPT,
            History::KeepAll => w.qos.resource_limits.max_samples.unwrap_or(32) + 2 * LOANS_KEPT,
        }
        .min(MAX_POOL_SLOTS);
        let size = size.max(room);
        // Not many more octets than MAX_POOL_OCTETS, with room for at
        // least the history of KEEP_LAST 1.
        let slots = slots.min((MAX_POOL_OCTETS / size.max(1)).max(2 + 2 * LOANS_KEPT));
        let pool = shm.create_pool(slots as u32, size)?;
        w.pool = Some(pool.clone());
        Ok(Some(pool))
    }

    /// The discovery data of a writer or reader, local or remote.
    pub(crate) fn endpoint_data(&self, guid: &Guid) -> Option<EndpointData> {
        let g = self.lock_any();
        g.writers
            .get(guid)
            .map(|w| &w.data)
            .or_else(|| g.readers.get(guid).map(|r| &r.data))
            .or_else(|| g.sedp.remote_writer(guid))
            .or_else(|| g.sedp.remote_reader(guid))
            .cloned()
    }

    /// The sequence number of the last change of local writer `writer`
    /// (0 if none): the next is one more.
    pub(crate) fn last_sequence_number(&self, writer: &Guid) -> Result<SequenceNumber> {
        self.lock_any()
            .writers
            .get(writer)
            .map(|w| w.rtps.last_sn())
            .ok_or(Error::AlreadyDeleted)
    }

    /// Whether participant `prefix` has acknowledged the latest SEDP
    /// announcement of local writer or reader `local`.
    pub(crate) fn is_announced_to(&self, local: &Guid, prefix: &GuidPrefix) -> bool {
        self.lock_any().sedp.is_announced_to(local, prefix)
    }

    /// Changes the discovery data of a local writer or reader with `f`,
    /// and announces it again.
    pub(crate) fn update_endpoint(
        &self,
        guid: &Guid,
        f: impl FnOnce(&mut EndpointData),
    ) -> Result<()> {
        {
            let mut g = self.lock()?;
            let inner = &mut *g;
            let events = if let Some(w) = inner.writers.get_mut(guid) {
                f(&mut w.data);
                let data = w.data.clone();
                inner.sedp_add_writer(data)
            } else if let Some(r) = inner.readers.get_mut(guid) {
                f(&mut r.data);
                let data = r.data.clone();
                inner.sedp_add_reader(data)
            } else {
                return Err(Error::AlreadyDeleted);
            };
            apply_sedp_events(inner, events, Instant::now());
        }
        self.flush();
        Ok(())
    }

    /// `assert_liveliness` of a local writer. A MANUAL_BY_TOPIC writer
    /// sends a HEARTBEAT with the liveliness flag to its readers
    /// (DDSI-RTPS 2.5, 8.7.2.2.3); a MANUAL_BY_PARTICIPANT one asserts
    /// the participant; it does nothing for an AUTOMATIC writer.
    pub(crate) fn assert_writer_liveliness(&self, writer: &Guid) -> Result<()> {
        let out = {
            let mut g = self.lock()?;
            let inner = &mut *g;
            let Some(kind) = inner.writers.get(writer).map(|w| w.qos.liveliness.kind) else {
                return Ok(());
            };
            if kind == LivelinessKind::Automatic {
                return Ok(());
            }
            inner.local_writer_asserted(*writer, Instant::now());
            match inner.writers.get_mut(writer) {
                Some(w) if kind == LivelinessKind::ManualByTopic => w.rtps.liveliness_heartbeat(),
                _ => Vec::new(),
            }
        };
        self.flush();
        // Like a HEARTBEAT that is lost on the way, one that cannot be
        // sent (to a locator kind not supported here, say) is not an
        // error of the call.
        for o in &out {
            let _ = self.send(&o.bytes, &o.locators);
        }
        Ok(())
    }

    /// Asks the readers of `writer` that have not acknowledged everything
    /// to answer now, rather than at the writer's next pause
    /// (`acknowledgment_batch`): for a call that waits for them. Takes
    /// the lock and gives it back.
    fn request_acknowledgment<'a>(
        &'a self,
        mut g: MutexGuard<'a, Inner>,
        writer: &Guid,
    ) -> MutexGuard<'a, Inner> {
        let out = match g.writers.get_mut(writer) {
            Some(w) => {
                w.rtps.request_acknowledgment();
                w.rtps.poll(Instant::now())
            }
            None => return g,
        };
        if out.is_empty() {
            return g;
        }
        drop(g);
        for o in &out {
            let _ = self.send(&o.bytes, &o.locators);
        }
        self.lock_any()
    }

    /// Waits until every matched reliable reader has acknowledged every
    /// sample `writer` wrote, or `timeout` passes.
    pub(crate) fn wait_for_acknowledgments(&self, writer: &Guid, timeout: Duration) -> Result<()> {
        let deadline = crate::participant::deadline_after(timeout);
        let g = self.lock()?;
        let mut g = self.request_acknowledgment(g, writer);
        loop {
            match g.writers.get(writer) {
                None => return Ok(()),
                Some(w) if w.rtps.is_all_acked() => return Ok(()),
                Some(_) => {}
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(Error::Timeout);
            }
            g = match self.acknowledged.wait_timeout(g, deadline - now) {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
            if g.deleted {
                return Err(Error::AlreadyDeleted);
            }
        }
    }
}

/// Applies SEDP match events to the local endpoints: a local writer
/// starts or stops sending to a remote reader, a local reliable reader
/// starts or stops tracking a remote writer.
fn apply_sedp_events(inner: &mut Inner, events: Vec<SedpEvent>, now: Instant) {
    for e in events {
        if matches!(
            e,
            SedpEvent::WriterDiscovered(_)
                | SedpEvent::WriterUpdated(_)
                | SedpEvent::WriterRemoved(_)
                | SedpEvent::ReaderDiscovered(_)
                | SedpEvent::ReaderUpdated(_)
                | SedpEvent::ReaderRemoved(_)
        ) {
            inner.discovery_changed.store(true, Ordering::Relaxed);
        }
        match e {
            SedpEvent::Matched { local, remote } => {
                #[cfg(feature = "security")]
                if let Some(sec) = &inner.security
                    && remote.prefix != local.prefix
                {
                    let writer = inner.writers.contains_key(&local);
                    let data = if writer {
                        inner.sedp.remote_reader(&remote)
                    } else {
                        inner.sedp.remote_writer(&remote)
                    };
                    if !data.is_some_and(|d| sec.remote_allowed(d, !writer)) {
                        continue;
                    }
                    sec.matched(local, remote, writer);
                }
                if let Some(w) = inner.writers.get_mut(&local) {
                    if w.add_match(remote) {
                        inner.pending.push((local, StatusMask::PUBLICATION_MATCHED));
                    }
                    if let Some(d) = inner.sedp.remote_reader(&remote) {
                        w.rtps.add_matched_reader(
                            remote,
                            MatchedReader {
                                unicast: select_unicast(
                                    &d.unicast_locators,
                                    &inner.local_addresses,
                                ),
                                multicast: d.multicast_locators.clone(),
                                reliable: d.reliability.kind == ReliabilityKind::Reliable,
                                // A TRANSIENT_LOCAL writer sends what it
                                // kept to the readers that ask for it.
                                history: w.transient_local()
                                    && d.durability >= DurabilityKind::TransientLocal,
                            },
                        );
                        // OpenDDS handles a HEARTBEAT in time that grows
                        // with its first sequence number (#124).
                        if inner
                            .spdp
                            .participant(&remote.prefix)
                            .is_some_and(|p| p.vendor_id == OPENDDS)
                        {
                            w.rtps.steady_heartbeat_first(&remote);
                        }
                        // Other implementations protect the payload of
                        // each DATA_FRAG on its own (#140).
                        #[cfg(feature = "security")]
                        if let (Some(sec), Some(e)) = (&inner.security, &w.payload_encoder)
                            && inner
                                .spdp
                                .participant(&remote.prefix)
                                .is_some_and(|p| protects_each_data_frag(p.vendor_id))
                        {
                            w.rtps.protect_fragments(
                                &remote,
                                Arc::new(crate::security::FragmentsOnTheirOwn {
                                    security: sec.clone(),
                                    writer: local,
                                    encoder: e.clone(),
                                }),
                            );
                        }
                    }
                } else if let Some(r) = inner.readers.get_mut(&local) {
                    let mut k = StatusMask::NONE;
                    if r.add_match(remote) {
                        k |= StatusMask::SUBSCRIPTION_MATCHED;
                    }
                    if let Some(d) = inner.sedp.remote_writer(&remote) {
                        r.writer_lifespan(remote, d.lifespan.to_std());
                        if r.writer_matched(
                            remote,
                            d.liveliness.kind,
                            d.liveliness.lease_duration.to_std(),
                            now,
                        ) {
                            k |= StatusMask::LIVELINESS_CHANGED;
                        }
                    }
                    if !k.is_empty() {
                        inner.pending.push((local, k));
                    }
                    if let (Some(rtps), Some(d)) =
                        (r.rtps.as_mut(), inner.sedp.remote_writer(&remote))
                    {
                        rtps.add_writer(
                            remote,
                            select_unicast(&d.unicast_locators, &inner.local_addresses),
                            d.multicast_locators.clone(),
                            now,
                        );
                        // Fast DDS answers the first ACKNACK only with
                        // base 0.
                        if inner
                            .spdp
                            .participant(&remote.prefix)
                            .is_some_and(|p| p.vendor_id == EPROSIMA)
                        {
                            rtps.ask_from_zero(&remote);
                        }
                        // RustDDS repairs fragments slowly (#127).
                        if inner
                            .spdp
                            .participant(&remote.prefix)
                            .is_some_and(|p| p.vendor_id == RUSTDDS)
                        {
                            rtps.ask_whole_changes(&remote);
                        }
                    }
                }
            }
            SedpEvent::Unmatched { local, remote } => {
                #[cfg(feature = "security")]
                if let Some(sec) = &inner.security {
                    sec.unmatched(local, remote);
                }
                if let Some(w) = inner.writers.get_mut(&local) {
                    if w.remove_match(&remote) {
                        inner.pending.push((local, StatusMask::PUBLICATION_MATCHED));
                    }
                    w.rtps.remove_reader(&remote);
                    w.trim();
                } else if let Some(r) = inner.readers.get_mut(&local) {
                    r.fragments.remove(&remote);
                    let k = r.writer_removed(&remote);
                    if !k.is_empty() {
                        inner.pending.push((local, k));
                    }
                    if let Some(rtps) = r.rtps.as_mut() {
                        rtps.remove_writer(&remote);
                    }
                }
            }
            SedpEvent::IncompatibleQos {
                local, policies, ..
            } => {
                if let Some(w) = inner.writers.get_mut(&local) {
                    w.incompatible.add(&policies);
                    inner
                        .pending
                        .push((local, StatusMask::OFFERED_INCOMPATIBLE_QOS));
                } else if let Some(r) = inner.readers.get_mut(&local) {
                    r.incompatible.add(&policies);
                    inner
                        .pending
                        .push((local, StatusMask::REQUESTED_INCOMPATIBLE_QOS));
                }
            }
            SedpEvent::InconsistentTopic { local, .. } => {
                let topic = if let Some(w) = inner.writers.get(&local) {
                    Some(w.data.topic_name.clone())
                } else {
                    inner.readers.get(&local).map(|r| r.data.topic_name.clone())
                };
                if let Some(topic) = topic {
                    inner
                        .inconsistent_topics
                        .entry(topic.clone())
                        .or_default()
                        .add();
                    inner.pending_topics.push(topic);
                }
            }
            _ => {}
        }
    }
    request_missing_types(inner);
}

/// Asks the participants whose endpoints announced types whose TypeObjects
/// are missing for them (TypeLookup getTypes, DDS-XTypes 1.3, 7.6.3.3.4),
/// with the other missing types their TypeInformation lists. When the
/// TypeInformation does not list all the types the type depends on, asks
/// for those too (getTypeDependencies).
fn request_missing_types(inner: &mut Inner) {
    let mut asks: BTreeMap<GuidPrefix, Vec<TypeIdentifier>> = BTreeMap::new();
    let mut dependencies: BTreeMap<GuidPrefix, Vec<TypeIdentifier>> = BTreeMap::new();
    for (id, remote) in inner.sedp.unresolved_types() {
        let registry = inner.sedp.registry();
        let info = inner
            .sedp
            .remote_writer(&remote)
            .or_else(|| inner.sedp.remote_reader(&remote))
            .and_then(|d| d.type_information.as_ref());
        let mut ids = vec![id];
        if let Some(info) = info {
            ids.extend(registry.missing(info));
            let m = &info.minimal;
            let listed = i32::try_from(m.dependent_typeids.len()).unwrap_or(i32::MAX);
            let root = &m.typeid_with_size.type_id;
            if m.dependent_typeid_count > listed
                && inner.type_requests.insert((root.clone(), remote.prefix))
            {
                dependencies
                    .entry(remote.prefix)
                    .or_default()
                    .push(root.clone());
            }
        }
        for id in ids {
            // A type of a strongly connected component is asked for as the
            // component (DDS-XTypes 1.3, 7.6.3.3.4.2).
            let id = id.scc_identifier().unwrap_or(id);
            if !registry.knows(&id) && inner.type_requests.insert((id.clone(), remote.prefix)) {
                asks.entry(remote.prefix).or_default().push(id);
            }
        }
    }
    for (server, type_ids) in asks {
        inner
            .typelookup
            .request(server, TypeLookupCall::GetTypes(GetTypesIn { type_ids }));
    }
    for (server, type_ids) in dependencies {
        inner.typelookup.request(
            server,
            TypeLookupCall::GetTypeDependencies(GetTypeDependenciesIn {
                type_ids,
                continuation_point: None,
            }),
        );
    }
}

/// Asks `server` for the COMPLETE TypeObjects of the type of `info` and
/// of those it depends on that are missing, for
/// [`DomainParticipant::discover_topic_type`]; and for the types it
/// depends on when `info` does not list them all.
fn request_complete_types(inner: &mut Inner, server: GuidPrefix, info: &TypeInformation) {
    let c = &info.complete;
    let root = &c.typeid_with_size.type_id;
    let registry = inner.sedp.registry();
    let requests = &mut inner.type_requests;
    let type_ids: Vec<TypeIdentifier> = std::iter::once(&c.typeid_with_size)
        .chain(&c.dependent_typeids)
        .map(|t| {
            t.type_id
                .scc_identifier()
                .unwrap_or_else(|| t.type_id.clone())
        })
        .filter(|id| !registry.knows(id))
        .filter(|id| requests.insert((id.clone(), server)))
        .collect();
    let listed = i32::try_from(c.dependent_typeids.len()).unwrap_or(i32::MAX);
    let dependencies = c.dependent_typeid_count > listed
        && inner.dependency_requests.insert((root.clone(), server));
    if !type_ids.is_empty() {
        inner
            .typelookup
            .request(server, TypeLookupCall::GetTypes(GetTypesIn { type_ids }));
    }
    if dependencies {
        inner.typelookup.request(
            server,
            TypeLookupCall::GetTypeDependencies(GetTypeDependenciesIn {
                type_ids: vec![root.clone()],
                continuation_point: None,
            }),
        );
    }
}

/// For the endpoints that wait for minimal TypeObjects, builds them from
/// the complete ones when those are here (`TypeRegistry::derive_minimal`):
/// Fast DDS 3.x answers a getTypes for minimal identifiers with complete
/// TypeObjects (rustorb-dds#159). Asks `server`, which answered so, for
/// the complete TypeObjects still missing for that. Returns how many
/// TypeObjects were added.
fn derive_minimal_types(inner: &mut Inner, server: GuidPrefix) -> usize {
    let mut added = 0;
    let mut ask = Vec::new();
    for (_, remote) in inner.sedp.unresolved_types() {
        let Some(info) = inner
            .sedp
            .remote_writer(&remote)
            .or_else(|| inner.sedp.remote_reader(&remote))
            .and_then(|d| d.type_information.clone())
        else {
            continue;
        };
        let registry = inner.sedp.registry_mut();
        added += registry.derive_minimal(&info);
        if remote.prefix == server && !registry.knows(&info.minimal.typeid_with_size.type_id) {
            ask.push(info);
        }
    }
    for info in ask {
        request_complete_types(inner, server, &info);
    }
    added
}

/// Takes in a TypeLookup reply: keeps the TypeObjects it brings and
/// matches again the endpoints that waited for them, or asks for the
/// types it says a type depends on.
fn type_lookup_replied(inner: &mut Inner, r: TypeLookupReplied, now: Instant) {
    match r.reply.data {
        TypeLookupReturn::GetTypes(Ok(out)) => {
            // Each TypeObject is checked against its TypeIdentifier.
            let mut added = inner.sedp.registry_mut().add_pairs(&out.types).unwrap_or(0);
            let complete = out
                .types
                .iter()
                .any(|p| matches!(p.type_object, TypeObject::Complete(_)));
            if complete {
                added += derive_minimal_types(inner, r.server);
            }
            inner.learnt_types += added;
            if added > 0 {
                let events = inner.sedp.rematch_unresolved();
                apply_sedp_events(inner, events, now);
            }
        }
        TypeLookupReturn::GetTypeDependencies(Ok(out)) if r.call.is_some() => {
            let registry = inner.sedp.registry();
            let type_ids: Vec<TypeIdentifier> = out
                .dependent_typeids
                .into_iter()
                .map(|t| t.type_id.scc_identifier().unwrap_or(t.type_id))
                .filter(|id| !registry.knows(id))
                .collect();
            let type_ids: Vec<TypeIdentifier> = type_ids
                .into_iter()
                .filter(|id| inner.type_requests.insert((id.clone(), r.server)))
                .collect();
            if !type_ids.is_empty() {
                inner
                    .typelookup
                    .request(r.server, TypeLookupCall::GetTypes(GetTypesIn { type_ids }));
            }
        }
        _ => {}
    }
}

/// A writer or reader of another participant, as discovered with SEDP
/// (DDSI-RTPS 2.5, 8.5.4): part of the `PublicationBuiltinTopicData` or
/// `SubscriptionBuiltinTopicData` of DDS 1.4 (2.2.5).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiscoveredEndpoint {
    /// The endpoint's GUID (`key`).
    pub guid: Guid,
    /// The GUID of its participant (`participant_key`).
    pub participant_guid: Guid,
    /// The topic name.
    pub topic_name: String,
    /// The type name.
    pub type_name: String,
    /// RELIABILITY.
    pub reliability: ReliabilityKind,
    /// DURABILITY.
    pub durability: DurabilityKind,
    /// USER_DATA: octets for the application (ROS 2 puts
    /// `typehash=...;` there).
    pub user_data: Vec<u8>,
    /// The period of DEADLINE; `None` is infinite.
    pub deadline: Option<Duration>,
    /// The duration of LIFESPAN (of a writer); `None` is infinite.
    pub lifespan: Option<Duration>,
    /// The kind of LIVELINESS.
    pub liveliness: LivelinessKind,
    /// The lease duration of LIVELINESS; `None` is infinite.
    pub liveliness_lease: Option<Duration>,
}

impl From<&EndpointData> for DiscoveredEndpoint {
    fn from(d: &EndpointData) -> Self {
        DiscoveredEndpoint {
            guid: d.guid,
            participant_guid: d.participant_guid,
            topic_name: d.topic_name.clone(),
            type_name: d.type_name.clone(),
            reliability: d.reliability.kind,
            durability: d.durability,
            user_data: d.user_data.clone(),
            deadline: d.deadline.to_std(),
            lifespan: d.lifespan.to_std(),
            liveliness: d.liveliness.kind,
            liveliness_lease: d.liveliness.lease_duration.to_std(),
        }
    }
}

/// A DDS domain participant (DDS 1.4, 2.2.2.2.1): the entry point that
/// creates topics, publishers and subscribers in one domain.
///
/// It runs a thread for discovery (SPDP and SEDP) and for receiving data.
/// Dropping the participant stops the thread; writers and readers made
/// from it stop working then.
pub struct DomainParticipant {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// The participant whose user traffic the receive threads handle
    /// themselves (`user_handler`); emptied when it is deleted.
    direct: Direct,
    /// The thread that publishes the messages of the security logging
    /// plugin, when they are distributed.
    #[cfg(feature = "security")]
    log_thread: Option<JoinHandle<()>>,
    /// The thread that asks OCSP again for the statuses, and what stops
    /// it.
    #[cfg(feature = "security")]
    ocsp_thread: Option<(JoinHandle<()>, std::sync::mpsc::Sender<()>)>,
}

impl std::fmt::Debug for DomainParticipant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DomainParticipant")
            .field("domain_id", &self.shared.domain_id)
            .field("guid_prefix", &self.shared.prefix)
            .finish()
    }
}

impl DomainParticipant {
    /// Joins a domain with the default settings.
    pub fn new(domain_id: u32) -> Result<Self> {
        Self::with_config(ParticipantConfig::new(domain_id))
    }

    /// Joins a domain.
    pub fn with_config(config: ParticipantConfig) -> Result<Self> {
        let domain_id = config.udp.domain_id;
        let direct: Direct = Arc::new(RwLock::new(None));
        #[allow(unused_mut)]
        let mut prefix = GuidPrefix::generate(VENDOR_ID);
        // Security first: a participant that may not join the domain is
        // refused before it opens any socket.
        #[cfg(feature = "security")]
        let security = match &config.security {
            Some(c) => {
                let s = Security::new(
                    c,
                    domain_id,
                    prefix,
                    SedpConfig::default().writer,
                    SedpConfig::default().reader,
                )?;
                prefix = s.prefix();
                Some(Arc::new(s))
            }
            None => None,
        };
        let (transport, incoming) =
            UdpTransport::open_with(&config.udp, Some(user_handler(&direct)))?;
        #[cfg(feature = "security")]
        let psk_kind = match (&security, &config.psk) {
            (Some(s), psk) => {
                let k = s.rtps_psk_protection_kind();
                if k.is_protected() && psk.is_none() {
                    return Err(Error::Security(format!(
                        "the governance asks for rtps_psk_protection_kind {k:?}, and {} is not given",
                        rustorb_dds_security::psk::SECRET_PASSPHRASE
                    )));
                }
                k
            }
            (None, Some(c)) => c.protection_kind.unwrap_or(ProtectionKind::Encrypt),
            (None, None) => ProtectionKind::None,
        };
        #[cfg(feature = "security")]
        let psk = match &config.psk {
            Some(c) if psk_kind.is_protected() => Some(Arc::new(
                PskProtection::new(c, psk_kind, domain_id, "")
                    .map_err(|e| Error::Security(format!("PSK: {e}")))?,
            )),
            _ => None,
        };
        let mut data = ParticipantData::new(prefix, VENDOR_ID);
        data.domain_id = Some(domain_id);
        data.available_builtin_endpoints.0 |=
            Sedp::BUILTIN_ENDPOINTS | Wlp::BUILTIN_ENDPOINTS | TypeLookup::BUILTIN_ENDPOINTS;
        data.metatraffic_unicast_locators = transport.discovery_unicast_locators();
        data.metatraffic_multicast_locators = transport.discovery_multicast_locators();
        data.default_unicast_locators = transport.user_unicast_locators();
        if config.user_multicast {
            data.default_multicast_locators = transport.user_multicast_locators();
        }
        #[cfg(feature = "shm")]
        let shm = if config.shared_memory {
            // Without shared memory (no /dev/shm, say), UDP alone.
            rustorb_rtps::shm::ShmTransport::open(
                &rustorb_rtps::shm::ShmConfig::default(),
                prefix,
                transport.injector(),
            )
            .ok()
        } else {
            None
        };
        #[cfg(feature = "shm")]
        if let Some(shm) = &shm {
            data.metatraffic_unicast_locators
                .push(shm.metatraffic_locator());
            data.default_unicast_locators.push(shm.user_locator());
        }
        data.lease_duration = rustorb_rtps::Duration::from_std(config.lease_duration);
        data.user_data = config.user_data.clone();
        #[cfg(feature = "security")]
        if let Some(s) = &security {
            s.announce(&mut data);
        } else if config.psk.is_some() {
            crate::security::announce_psk(&mut data, psk_kind);
        }
        let mut spdp_config = SpdpConfig::new(domain_id, transport.discovery_multicast_locators());
        spdp_config.announce_period = config.announce_period;
        let discovery_changed = Arc::new(AtomicBool::new(false));
        let inner = Inner {
            discovery_changed: discovery_changed.clone(),
            spdp: Spdp::new(data, spdp_config),
            sedp: Sedp::new(prefix, VENDOR_ID, SedpConfig::default()),
            wlp: Wlp::new(
                prefix,
                VENDOR_ID,
                SedpConfig::default().writer,
                SedpConfig::default().reader,
            ),
            wlp_secure: None,
            spdp_secure: None,
            typelookup: TypeLookup::new(
                prefix,
                VENDOR_ID,
                SedpConfig::default().writer,
                SedpConfig::default().reader,
            ),
            type_requests: HashSet::new(),
            dependency_requests: HashSet::new(),
            learnt_types: 0,
            next_automatic: None,
            manual_pending: false,
            next_manual: Instant::now(),
            persistence_directory: config.effective_persistence_directory(),
            writer_config: config.writer,
            reader_config: config.reader,
            next_entity: 1,
            local_addresses: transport.unicast_addresses().to_vec(),
            writers: FastMap::default(),
            readers: FastMap::default(),
            deleted: false,
            pending: Vec::new(),
            types: HashMap::new(),
            dynamic_types: HashMap::new(),
            inconsistent_topics: HashMap::new(),
            pending_topics: Vec::new(),
            topic_listeners: HashMap::new(),
            listener: None,
            #[cfg(feature = "security")]
            security: security.clone(),
        };
        #[cfg(feature = "security")]
        let inner = {
            let mut inner = inner;
            if let Some(s) = &inner.security {
                if s.discovery_protected() {
                    inner.sedp.enable_secure();
                    let mut secure = SpdpSecure::new(
                        prefix,
                        VENDOR_ID,
                        SedpConfig::default().writer,
                        SedpConfig::default().reader,
                    );
                    secure.write(inner.spdp.local());
                    inner.spdp_secure = Some(secure);
                }
                if s.liveliness_protected() {
                    inner.wlp_secure = Some(Wlp::new_secure(
                        prefix,
                        VENDOR_ID,
                        SedpConfig::default().writer,
                        SedpConfig::default().reader,
                    ));
                }
            }
            inner
        };
        let shared = Arc::new_cyclic(|this| Shared {
            this: this.clone(),
            waitsets: Mutex::new(Vec::new()),
            transport,
            #[cfg(feature = "shm")]
            shm,
            prefix,
            domain_id,
            inner: Mutex::new(inner),
            discovery_changed,
            discovery: Mutex::new(None),
            announce_type_information: config.type_information,
            data_arrived: Condvar::new(),
            acknowledged: Condvar::new(),
            stop: AtomicBool::new(false),
            drop_one_in: config.drop_one_in.filter(|n| *n > 0),
            #[cfg(feature = "security")]
            security,
            #[cfg(feature = "security")]
            psk,
            drop_state: AtomicU64::new(
                u64::from_le_bytes(prefix.0[4..12].try_into().expect("8 bytes")) | 1,
            ),
        });
        *direct.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::downgrade(&shared));
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name(format!("rustorb-dds-{domain_id}"))
            .spawn(move || run(s, incoming))?;
        #[allow(unused_mut)]
        let mut participant = DomainParticipant {
            shared,
            thread: Some(thread),
            direct,
            #[cfg(feature = "security")]
            log_thread: None,
            #[cfg(feature = "security")]
            ocsp_thread: None,
        };
        #[cfg(feature = "security")]
        participant.start_security_log()?;
        #[cfg(feature = "security")]
        participant.start_ocsp_refresh()?;
        Ok(participant)
    }

    /// With OCSP and a refresh period: a thread that asks again, each
    /// period, for this participant's status and those of its
    /// authenticated peers, and revokes the peers found revoked.
    #[cfg(feature = "security")]
    fn start_ocsp_refresh(&mut self) -> Result<()> {
        let Some(period) = self.shared.security.as_ref().and_then(|s| s.ocsp_refresh()) else {
            return Ok(());
        };
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let shared = self.shared.clone();
        let t = std::thread::Builder::new()
            .name(format!("rustorb-dds-{}-ocsp", self.shared.domain_id))
            .spawn(move || {
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(period)
                {
                    let Some(sec) = shared.security.clone() else {
                        return;
                    };
                    for prefix in sec.check_ocsp() {
                        let _ = revoke(&shared, &sec, prefix);
                    }
                }
            })?;
        self.ocsp_thread = Some((t, tx));
        Ok(())
    }

    /// With the logging plugin of DDS Security distributing its messages
    /// (10.6): a writer of [`LOG_TOPIC`](crate::security_log::LOG_TOPIC),
    /// and a thread that writes there what the plugin logs.
    #[cfg(feature = "security")]
    fn start_security_log(&mut self) -> Result<()> {
        use crate::security_log::{BuiltinLoggingTypeV2, LOG_TOPIC};
        let Some(logger) = self
            .shared
            .security
            .as_ref()
            .and_then(|s| s.logger())
            .filter(|l| l.options().distribute)
            .cloned()
        else {
            return Ok(());
        };
        let topic = self.create_topic::<BuiltinLoggingTypeV2>(LOG_TOPIC)?;
        let writer = self.create_publisher()?.create_datawriter_with_qos(
            &topic,
            DataWriterQos {
                history: History::KeepLast(64),
                ..DataWriterQos::default()
            },
        )?;
        let (tx, rx) = std::sync::mpsc::channel::<BuiltinLoggingTypeV2>();
        logger.attach(tx);
        self.log_thread = Some(
            std::thread::Builder::new()
                .name(format!("rustorb-dds-{}-log", self.shared.domain_id))
                .spawn(move || {
                    for m in rx {
                        let _ = writer.write(&m);
                    }
                })?,
        );
        Ok(())
    }

    /// The domain id.
    pub fn domain_id(&self) -> u32 {
        self.shared.domain_id
    }

    /// The participant's GUID.
    pub fn guid(&self) -> Guid {
        Guid::new(self.shared.prefix, EntityId::PARTICIPANT)
    }

    /// Registers the type `T` with its DDS-XTypes description
    /// (`register_type`, DDS-XTypes 1.3, 7.6.3.2): the writers and readers
    /// of `T` created afterwards announce its TypeInformation, and are
    /// matched with remote endpoints by type assignability rather than by
    /// type name (see [`crate::DataReaderQos::type_consistency`]).
    /// rustorb-idl writes [`DescribeType`] with `-Wbxtypes`.
    ///
    /// Registering a type again does nothing. Fails with
    /// [`Error::Unsupported`] for a type that has no TypeObjects (one that
    /// depends on itself).
    pub fn register_type<T: TopicType + DescribeType>(&self) -> Result<()> {
        let objects = TypeObjects::of::<T>()
            .map_err(|_| Error::Unsupported("a type that cannot be described"))?;
        let ty = DynamicType::new(T::describe_type());
        self.add_type(T::TYPE_NAME, objects, ty).map(|_| ())
    }

    /// Registers a type known at run time (`register_type` with a
    /// DynamicType, DDS-XTypes 1.3, 7.6.3.2), under its name: as
    /// [`register_type`](Self::register_type) does for a type the program
    /// was built with. Registering the same type again does nothing; a
    /// different type of a name already registered fails with
    /// [`Error::PreconditionNotMet`].
    pub fn register_dynamic_type(&self, ty: &DynamicType) -> Result<()> {
        let objects = TypeObjects::new(ty.as_type())?;
        if !self.add_type(&ty.get_name(), objects, ty.clone())? {
            return Err(Error::PreconditionNotMet);
        }
        Ok(())
    }

    /// Registers `objects` under `name`. False when another type has that
    /// name.
    fn add_type(&self, name: &str, objects: TypeObjects, ty: DynamicType) -> Result<bool> {
        {
            let mut g = self.shared.lock()?;
            let inner = &mut *g;
            if let Some(known) = inner.types.get(name) {
                return Ok(known.information == objects.information);
            }
            inner.sedp.registry_mut().add_type(&objects);
            inner.types.insert(name.to_owned(), objects);
            inner.dynamic_types.insert(name.to_owned(), ty);
            let events = inner.sedp.rematch_unresolved();
            apply_sedp_events(inner, events, Instant::now());
        }
        self.shared.flush();
        Ok(true)
    }

    /// Creates a topic named `name` of a type known at run time, whose
    /// samples are [`DynamicData`]: its writers and readers are a
    /// `DynamicDataWriter` and a `DynamicDataReader` (DDS-XTypes 1.3,
    /// 7.5.2.12). The type is registered as by
    /// [`register_dynamic_type`](Self::register_dynamic_type), so that
    /// endpoints match by type assignability.
    pub fn create_dynamic_topic(&self, name: &str, ty: &DynamicType) -> Result<Topic<DynamicData>> {
        self.register_dynamic_type(ty)?;
        Ok(Topic::new(
            name,
            self.shared.clone(),
            Arc::new(Dynamic::new(ty)),
        ))
    }

    /// Creates a topic named `name` of a type known at run time, whose
    /// samples are passed already serialized ([`RawSample`]: the
    /// encapsulation header and the value). The type is registered as by
    /// [`register_dynamic_type`](Self::register_dynamic_type), so that
    /// endpoints match as those of
    /// [`create_dynamic_topic`](Self::create_dynamic_topic) do; the
    /// samples are not checked against it. A writer refuses a sample
    /// whose header is of another data representation than its own; a
    /// reader gives each payload as it came, in the representation and
    /// byte order of its writer.
    pub fn create_raw_topic(&self, name: &str, ty: &DynamicType) -> Result<Topic<RawSample>> {
        self.register_dynamic_type(ty)?;
        Ok(Topic::new(
            name,
            self.shared.clone(),
            Arc::new(Raw::new(ty)),
        ))
    }

    /// The type of the topic `topic_name` as the other participants know
    /// it, for a program that was not built with it: the type of a remote
    /// writer (or else reader) of the topic that announced its
    /// TypeInformation, made from its COMPLETE TypeObjects, which the
    /// participant asks the remote participant for with the TypeLookup
    /// service (DDS-XTypes 1.3, 7.6.3.3). `None` when no such endpoint
    /// was discovered, or its TypeObjects did not come, within `timeout`.
    ///
    /// Then [`create_dynamic_topic`](Self::create_dynamic_topic) makes a
    /// topic of it, whose readers read the samples of that writer.
    pub fn discover_topic_type(
        &self,
        topic_name: &str,
        timeout: Duration,
    ) -> Result<Option<DynamicType>> {
        let deadline = crate::participant::deadline_after(timeout);
        loop {
            {
                let mut g = self.shared.lock()?;
                let inner = &mut *g;
                let infos: Vec<(GuidPrefix, TypeInformation)> = inner
                    .sedp
                    .remote_writers()
                    .chain(inner.sedp.remote_readers())
                    .filter(|d| d.topic_name == topic_name)
                    .filter_map(|d| Some((d.guid.prefix, d.type_information.clone()?)))
                    .collect();
                for (_, info) in &infos {
                    let root = &info.complete.typeid_with_size.type_id;
                    if let Ok(ty) = DynamicTypeBuilderFactory::create_type_w_type_identifier(
                        root,
                        inner.sedp.registry(),
                    ) {
                        return Ok(Some(ty));
                    }
                }
                for (server, info) in &infos {
                    request_complete_types(inner, *server, info);
                }
            }
            self.shared.flush();
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// How many TypeObjects of remote types this participant got from
    /// other participants with the TypeLookup service (DDS-XTypes 1.3,
    /// 7.6.3.3). It asks for them when an endpoint announces a type whose
    /// TypeObject it does not have, to check assignability.
    pub fn learnt_types(&self) -> usize {
        self.shared.lock_any().learnt_types
    }

    /// Creates a topic of type `T`, named `name`.
    pub fn create_topic<T: TopicType + 'static>(&self, name: &str) -> Result<Topic<T>> {
        Ok(Topic::new(
            name,
            self.shared.clone(),
            Arc::new(Typed::<T>::new()),
        ))
    }

    /// Creates a content filtered topic named `name` (DDS 1.4,
    /// 2.2.2.2.1.7): its readers get the samples of `related` that pass
    /// the filter `filter_expression` (DDS 1.4, Annex B; see
    /// [`ContentFilter`]) with `expression_parameters` for its `%n`.
    ///
    /// The filter reads the fields of the samples by their names in the
    /// type's description, so the type must be registered: a dynamic
    /// topic's is, and a [`TopicType`] needs
    /// [`register_type`](Self::register_type) first, or this fails with
    /// [`Error::PreconditionNotMet`]. A filter expression that is not
    /// valid for the type fails with [`Error::Dynamic`].
    pub fn create_contentfilteredtopic<T>(
        &self,
        name: &str,
        related: &Topic<T>,
        filter_expression: &str,
        expression_parameters: &[String],
    ) -> Result<ContentFilteredTopic<T>> {
        let ty = self
            .shared
            .dynamic_type(related.type_name())?
            .ok_or(Error::PreconditionNotMet)?;
        let filter = ContentFilter::new(&ty, filter_expression, expression_parameters)?;
        Ok(ContentFilteredTopic::new(name, related, filter))
    }

    /// Creates a publisher in the default partition.
    pub fn create_publisher(&self) -> Result<Publisher> {
        self.create_publisher_with_qos(PublisherQos::default())
    }

    /// Creates a publisher with the given QoS (its partitions).
    pub fn create_publisher_with_qos(&self, qos: PublisherQos) -> Result<Publisher> {
        Ok(Publisher::new(
            self.shared.clone(),
            PublisherEntity::new(qos),
        ))
    }

    /// Creates a subscriber in the default partition.
    pub fn create_subscriber(&self) -> Result<Subscriber> {
        self.create_subscriber_with_qos(SubscriberQos::default())
    }

    /// Creates a subscriber with the given QoS (its partitions).
    pub fn create_subscriber_with_qos(&self, qos: SubscriberQos) -> Result<Subscriber> {
        Ok(Subscriber::from_entity(
            self.shared.clone(),
            SubscriberEntity::new(qos),
        ))
    }

    /// Sets the participant's listener (`set_listener`, DDS 1.4,
    /// 2.2.2.1.1), replacing any earlier one: it is called for the
    /// statuses in `mask` of its entities that their own listeners, and
    /// those of their publishers, subscribers or topics, do not take
    /// (2.2.4.3.1). See [`DomainParticipantListener`].
    pub fn set_listener(
        &self,
        listener: impl DomainParticipantListener + 'static,
        mask: StatusMask,
    ) {
        // The one before is dropped with no lock held (#117).
        let before = self
            .shared
            .lock_any()
            .listener
            .replace((Arc::new(listener), mask));
        drop(before);
    }

    /// Removes the participant's listener.
    pub fn clear_listener(&self) {
        let before = self.shared.lock_any().listener.take();
        drop(before);
    }

    /// Asserts the liveliness of the participant's MANUAL_BY_PARTICIPANT
    /// writers (`assert_liveliness`, DDS 1.4, 2.2.2.2.1.19). Writing with
    /// any of them does too.
    pub fn assert_liveliness(&self) -> Result<()> {
        self.shared.lock()?.participant_asserted(Instant::now());
        self.shared.flush();
        Ok(())
    }

    /// Sets the condition triggered (set to true) each time what
    /// [`discovered_publications`](Self::discovered_publications) and
    /// [`discovered_subscriptions`](Self::discovered_subscriptions) give
    /// has changed: a writer or reader of another participant found,
    /// changed or gone. The program sets it back to false. `None` takes
    /// it away. For a layer that keeps a picture of the domain (the ROS 2
    /// graph).
    pub fn set_discovery_condition(&self, condition: Option<GuardCondition>) {
        *self
            .shared
            .discovery
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = condition;
    }

    /// The GUID prefixes of the other participants discovered.
    pub fn discovered_participants(&self) -> Vec<GuidPrefix> {
        let g = self.shared.lock_any();
        let mut v: Vec<GuidPrefix> = g.spdp.participants().map(|p| p.guid_prefix).collect();
        v.sort();
        v
    }

    /// The USER_DATA that the discovered participant `prefix` announced
    /// (ROS 2 puts `enclave=...;` there). `None` when no such participant
    /// is known.
    pub fn discovered_participant_user_data(&self, prefix: &GuidPrefix) -> Option<Vec<u8>> {
        let g = self.shared.lock_any();
        g.spdp.participant(prefix).map(|p| p.user_data.clone())
    }

    /// The writers of other participants discovered (with SEDP), with
    /// what they announced: the `PublicationBuiltinTopicData` of DDS 1.4
    /// (2.2.5), in part. Those of topic `topic_name` only, when given.
    pub fn discovered_publications(&self, topic_name: Option<&str>) -> Vec<DiscoveredEndpoint> {
        let g = self.shared.lock_any();
        let mut v: Vec<DiscoveredEndpoint> = g
            .sedp
            .remote_writers()
            .filter(|d| topic_name.is_none_or(|t| d.topic_name == t))
            .map(DiscoveredEndpoint::from)
            .collect();
        v.sort_by_key(|d| d.guid);
        v
    }

    /// The readers of other participants discovered, as
    /// [`Self::discovered_publications`] the writers.
    pub fn discovered_subscriptions(&self, topic_name: Option<&str>) -> Vec<DiscoveredEndpoint> {
        let g = self.shared.lock_any();
        let mut v: Vec<DiscoveredEndpoint> = g
            .sedp
            .remote_readers()
            .filter(|d| topic_name.is_none_or(|t| d.topic_name == t))
            .map(DiscoveredEndpoint::from)
            .collect();
        v.sort_by_key(|d| d.guid);
        v
    }

    /// A writer or reader of another participant, by its GUID: for
    /// instance the writer of a sample ([`crate::SampleInfo::writer`]),
    /// to read the USER_DATA it announced.
    pub fn discovered_endpoint(&self, guid: &Guid) -> Option<DiscoveredEndpoint> {
        let g = self.shared.lock_any();
        g.sedp
            .remote_writer(guid)
            .or_else(|| g.sedp.remote_reader(guid))
            .map(DiscoveredEndpoint::from)
    }

    /// Revokes the identity of the authenticated participant `prefix`
    /// (DDS Security 1.2, on_revoke_identity, 9.3.2.12.2): communication
    /// with it ends and its certificate is not authenticated again. When
    /// the governance has `<enable_key_revision>true</enable_key_revision>`,
    /// the key material it had is revised as [`Self::revise_keys`] does,
    /// so that it cannot read what is sent from now on. Whether `prefix`
    /// was an authenticated participant; `PreconditionNotMet` without
    /// DDS Security.
    #[cfg(feature = "security")]
    pub fn revoke_participant(&self, prefix: GuidPrefix) -> Result<bool> {
        let sec = self
            .shared
            .security
            .clone()
            .ok_or(Error::PreconditionNotMet)?;
        revoke(&self.shared, &sec, prefix)
    }

    /// Revises the key material of the participant and of its endpoints
    /// (DDS Security 1.2, revise_local_entity_keys, 9.8.9.5): the new
    /// revision goes to the authenticated participants matched, and is
    /// used once they acknowledge it or after 2 seconds. The volatile
    /// message endpoints keep their keys, which belong to one peer each.
    /// Readers keep the last 8 revisions of what they receive, and writers
    /// send the earlier revisions to readers that match later, for the
    /// changes kept in their history. The revision number of the
    /// participant's key material (0 without RTPS protection);
    /// `PreconditionNotMet` without DDS Security.
    #[cfg(feature = "security")]
    pub fn revise_keys(&self) -> Result<i32> {
        let sec = self
            .shared
            .security
            .as_ref()
            .ok_or(Error::PreconditionNotMet)?;
        Ok(sec.revise_keys(Instant::now()))
    }
}

/// Revokes the identity of `prefix` and forgets it.
#[cfg(feature = "security")]
fn revoke(shared: &Shared, sec: &Security, prefix: GuidPrefix) -> Result<bool> {
    let now = Instant::now();
    if !sec.revoke_participant(&prefix, now) {
        return Ok(false);
    }
    {
        let mut g = shared.lock()?;
        participant_event(
            &mut g,
            ParticipantEvent::Removed(prefix, rustorb_rtps::spdp::RemovalReason::Disposed),
            now,
        );
    }
    shared.flush();
    Ok(true)
}

impl Drop for DomainParticipant {
    fn drop(&mut self) {
        #[cfg(feature = "security")]
        if let Some((t, stop)) = self.ocsp_thread.take() {
            drop(stop);
            let _ = t.join();
        }
        // The security log writer goes first, while the participant still
        // works.
        #[cfg(feature = "security")]
        if let Some(t) = self.log_thread.take() {
            if let Some(l) = self.shared.security.as_ref().and_then(|s| s.logger()) {
                l.close();
            }
            let _ = t.join();
        }
        // The authenticated participants take the deletion only from
        // DCPSParticipantsSecure (DDS Security 1.2, 7.5.1.6): it is
        // written there, and the thread is given a moment to deliver it.
        let disposed = {
            let mut g = self.shared.lock_any();
            g.spdp_secure.as_mut().map(SpdpSecure::dispose)
        };
        if let Some(sn) = disposed {
            let deadline = Instant::now() + SECURE_DISPOSE_WAIT;
            while Instant::now() < deadline
                && !self
                    .shared
                    .lock_any()
                    .spdp_secure
                    .as_ref()
                    .is_none_or(|s| s.is_acked_by_all(sn))
            {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        // The receive threads stop handling the user traffic (waiting
        // for those doing it now): what comes now goes to the queue of
        // the participant's thread, which stops next.
        *self.direct.write().unwrap_or_else(PoisonError::into_inner) = None;
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let mut g = self.shared.lock_any();
        g.deleted = true;
        // The files of PERSISTENT writers are let go of now, for the
        // writers of a participant created next, rather than when the
        // last handle of an entity of this one is dropped.
        for w in g.writers.values_mut() {
            w.store = None;
        }
        // The reliable readers acknowledge what came, without waiting for
        // the writers' next HEARTBEAT: a writer that waits for
        // acknowledgments (OpenDDS's, say) is not left waiting for this
        // participant's readers until it notices they are gone.
        let now = Instant::now();
        let mut acks = Vec::new();
        for r in g.readers.values_mut() {
            if let Some(rtps) = r.rtps.as_mut() {
                acks.extend(rtps.acknowledge_now(now));
            }
        }
        // Tell the others at once, rather than letting the lease run out
        // (8.5.3.1).
        let (bytes, to) = g.spdp.dispose();
        let to = to.to_vec();
        drop(g);
        for o in acks {
            let _ = self.shared.send(&o.bytes, &o.locators);
        }
        let _ = self.shared.send(&bytes, &to);
        self.shared.data_arrived.notify_all();
        self.shared.acknowledged.notify_all();
        self.shared.wake_waitsets();
    }
}

/// How long deleting a participant waits for its dispose on
/// DCPSParticipantsSecure to be acknowledged.
const SECURE_DISPOSE_WAIT: Duration = Duration::from_millis(300);

/// The longest the thread sleeps, so that it sees the stop flag.
const MAX_WAIT: Duration = Duration::from_millis(50);

fn run(shared: Arc<Shared>, incoming: UdpIncoming) {
    let mut next = None;
    let mut last_full: Option<Instant> = None;
    while !shared.stop.load(Ordering::Relaxed) {
        let wait = next.map_or(MAX_WAIT, |t: Instant| {
            t.saturating_duration_since(Instant::now()).min(MAX_WAIT)
        });
        let mut datagrams = Vec::new();
        if let Some(d) = incoming.recv_timeout(wait) {
            datagrams.push(d);
            while let Some(d) = incoming.try_recv() {
                datagrams.push(d);
            }
        }
        let user = datagrams.iter().filter(|d| d.channel.is_user()).count();
        // Discovery and the timers when they have something due, when a
        // discovery datagram came, and at least every FULL_STEP_EVERY:
        // not for each burst of user traffic, which a writer's ACKNACKs
        // would otherwise make wait on the lock (#173).
        let now = Instant::now();
        let full = user < datagrams.len()
            || datagrams.is_empty()
            || next.is_none_or(|t| t <= now)
            || last_full.is_none_or(|t| now.duration_since(t) >= FULL_STEP_EVERY);
        if full {
            last_full = Some(now);
        }
        next = step(&shared, datagrams, full);
        incoming.handled(user);
    }
}

/// The longest the participant's thread goes, while it receives user
/// traffic, without looking at discovery and the timers.
const FULL_STEP_EVERY: Duration = Duration::from_millis(1);

/// When the participant's thread next has something due: discovery, the
/// timers, and the endpoints' heartbeats and acknowledgments.
fn next_deadline(g: &Inner) -> Option<Instant> {
    let manual = g.manual_pending.then_some(g.next_manual);
    [
        g.spdp.next_deadline(),
        g.sedp.next_deadline(),
        g.wlp.next_deadline(),
        g.wlp_secure.as_ref().and_then(Wlp::next_deadline),
        g.spdp_secure.as_ref().and_then(SpdpSecure::next_deadline),
        g.typelookup.next_deadline(),
        g.next_automatic,
        manual,
        #[cfg(feature = "security")]
        g.security.as_ref().and_then(|s| s.next_deadline()),
    ]
    .into_iter()
    .chain(g.writers.values().map(|w| w.rtps.next_deadline()))
    .chain(
        g.readers
            .values()
            .map(|r| r.rtps.as_ref().and_then(|r| r.next_deadline())),
    )
    .flatten()
    .min()
}

/// The participant whose user traffic the receive threads handle.
type Direct = Arc<RwLock<Option<Weak<Shared>>>>;

/// Handles user traffic on the thread that received it, rather than
/// handing it to the participant's thread: one hand-over between threads
/// fewer for each message (#111). Before the participant is made, and
/// once it is deleted, the datagrams go to the participant's queue.
///
/// The participant is upgraded only while `direct` is read-locked, and
/// `DomainParticipant::drop` empties `direct` under the write lock
/// while it still holds the participant: a receive thread never holds
/// the last reference, whose drop would join that thread.
fn user_handler(direct: &Direct) -> UserHandler {
    let direct = direct.clone();
    Arc::new(move |d| {
        let g = direct.read().unwrap_or_else(PoisonError::into_inner);
        let Some(shared) = g.as_ref().and_then(Weak::upgrade) else {
            return Some(d);
        };
        if shared.stop.load(Ordering::Relaxed) {
            return Some(d);
        }
        step(&shared, vec![d], false);
        None
    })
}

/// Handles received datagrams and sends what the endpoints have due, and
/// with `discovery` what discovery and the timers have due.
fn step(shared: &Shared, datagrams: Vec<Datagram>, discovery: bool) -> Option<Instant> {
    let now = Instant::now();
    let mut out: Vec<(Vec<u8>, Vec<Locator>)> = Vec::new();
    let next;
    {
        let mut g = shared.lock_any();
        let inner = &mut *g;
        let mut acked = false;
        for d in datagrams {
            // A message protected with the pre-shared key is decoded
            // first; with PSK protection on, a message protected with
            // neither the pre-shared key nor a participant key is dropped.
            #[cfg(feature = "security")]
            let d = match &shared.psk {
                Some(psk) => match rustorb_dds_security::crypto::message_prefix_flags(&d.data) {
                    Some(f) if f & rustorb_dds_security::crypto::prefix_flag::PSK != 0 => {
                        match psk.decode(&d.data) {
                            Ok(b) => Datagram { data: b, ..d },
                            Err(_) => continue,
                        }
                    }
                    Some(_) if inner.security.is_some() => d,
                    _ => continue,
                },
                None => d,
            };
            #[cfg(feature = "security")]
            let d = match &inner.security {
                Some(sec) => match sec.decode(&d.data) {
                    Some(b) => {
                        let b = b.into_owned();
                        if matches!(
                            d.channel,
                            Channel::DiscoveryMulticast | Channel::DiscoveryUnicast
                        ) {
                            sec.handle_discovery(&b, now);
                        }
                        Datagram { data: b, ..d }
                    }
                    None => continue,
                },
                None => d,
            };
            match d.channel {
                Channel::DiscoveryMulticast | Channel::DiscoveryUnicast => {
                    for e in inner.spdp.handle_message(&d.data, now) {
                        participant_event(inner, e, now);
                    }
                    let events = inner.sedp.handle_message(&d.data, now);
                    apply_sedp_events(inner, events, now);
                    for a in inner.wlp.handle_message(&d.data, now) {
                        inner.remote_participant_asserted(a.participant, a.kind, now);
                    }
                    if let Some(w) = inner.wlp_secure.as_mut() {
                        for a in w.handle_message(&d.data, now) {
                            inner.remote_participant_asserted(a.participant, a.kind, now);
                        }
                    }
                    if let Some(s) = inner.spdp_secure.as_mut() {
                        for e in s.handle_message(&d.data, now) {
                            if let Some(e) = inner.spdp.handle_secure(e, now) {
                                participant_event(inner, e, now);
                            }
                        }
                    }
                    let replies =
                        inner
                            .typelookup
                            .handle_message(&d.data, now, inner.sedp.registry());
                    for r in replies {
                        type_lookup_replied(inner, r, now);
                    }
                }
                Channel::UserMulticast | Channel::UserUnicast => {
                    if shared.should_drop() {
                        continue;
                    }
                    acked |= user_traffic(shared.prefix, inner, d.data.into(), now);
                }
            }
        }
        if discovery {
            for e in inner.spdp.remove_expired(now) {
                participant_event(inner, e, now);
            }
            inner.check_timers(now);
            if let Some((bytes, to)) = inner.spdp.poll_announce(now) {
                out.push((bytes, to.to_vec()));
            }
            for o in inner.sedp.poll(now) {
                out.push((o.bytes, o.locators));
            }
            for o in inner.wlp.poll(now) {
                out.push((o.bytes, o.locators));
            }
            if let Some(w) = inner.wlp_secure.as_mut() {
                for o in w.poll(now) {
                    out.push((o.bytes, o.locators));
                }
            }
            if let Some(s) = inner.spdp_secure.as_mut() {
                for o in s.poll(now) {
                    out.push((o.bytes, o.locators));
                }
            }
            for o in inner.typelookup.poll(now) {
                out.push((o.bytes, o.locators));
            }
            #[cfg(feature = "security")]
            if let Some(sec) = inner.security.clone() {
                let (o, events) = sec.poll(now);
                out.extend(o.into_iter().map(|o| (o.bytes, o.locators)));
                for e in events {
                    match e {
                        PeerEvent::Ready(p) => participant_ready(inner, &p, now),
                    }
                }
            }
        }
        for w in inner.writers.values_mut() {
            for o in w.rtps.poll(now) {
                out.push((o.bytes, o.locators));
            }
            w.trim();
        }
        for r in inner.readers.values_mut() {
            if let Some(rtps) = r.rtps.as_mut() {
                for o in rtps.poll(now) {
                    out.push((o.bytes, o.locators));
                }
            }
        }
        if acked {
            shared.acknowledged.notify_all();
        }
        next = discovery.then(|| next_deadline(inner)).flatten();
    }
    // The readers' waiters and listeners first: sending (an ACKNACK, say)
    // takes a while, and the data does not wait for it (#111).
    shared.flush();
    for (bytes, to) in out {
        // Discovery and reliable traffic are repeated, so a datagram
        // that cannot be sent now is sent again later.
        let _ = shared.send(&bytes, &to);
        rustorb_rtps::pool::messages().put(bytes);
    }
    next
}

fn participant_event(inner: &mut Inner, e: ParticipantEvent, now: Instant) {
    match e {
        ParticipantEvent::Discovered(p) | ParticipantEvent::Updated(p) => {
            #[cfg(feature = "security")]
            if let Some(sec) = &inner.security
                && !sec.participant_discovered(&p, now)
            {
                return;
            }
            participant_ready(inner, &p, now);
        }
        ParticipantEvent::Removed(prefix, _) => {
            #[cfg(feature = "security")]
            if let Some(sec) = &inner.security {
                sec.participant_removed(&prefix);
            }
            inner.wlp.remove_participant(&prefix);
            if let Some(w) = inner.wlp_secure.as_mut() {
                w.remove_participant(&prefix);
            }
            if let Some(s) = inner.spdp_secure.as_mut() {
                s.remove_participant(&prefix);
            }
            inner.typelookup.remove_participant(&prefix);
            inner.type_requests.retain(|(_, p)| *p != prefix);
            let events = inner.sedp.remove_participant(&prefix);
            apply_sedp_events(inner, events, now);
        }
    }
}

/// Discovery goes on with a participant (after authentication, with
/// security).
fn participant_ready(inner: &mut Inner, p: &ParticipantData, now: Instant) {
    inner.sedp.add_participant(p, now);
    inner.wlp.add_participant(p, now);
    if let Some(w) = inner.wlp_secure.as_mut() {
        w.add_participant(p, now);
    }
    if let Some(s) = inner.spdp_secure.as_mut() {
        s.add_participant(p, now);
    }
    inner.typelookup.add_participant(p, now);
}

/// Handles a user-traffic message: DATA, DATA_FRAG, GAP, HEARTBEAT and
/// HEARTBEAT_FRAG for the local readers, ACKNACK and NACK_FRAG for the
/// local writers. Returns whether some writer got an ACKNACK.
fn user_traffic(local: GuidPrefix, inner: &mut Inner, bytes: Octets, now: Instant) -> bool {
    let mut acked = false;
    let Some((_, received)) = receive_shared(&bytes, local) else {
        return false;
    };
    for r in received {
        let src = r.source_prefix;
        match r.submessage {
            Submessage::AckNack(a) => {
                if let Some(w) = inner.writers.get_mut(&Guid::new(local, a.writer_id)) {
                    w.rtps.handle_acknack(Guid::new(src, a.reader_id), &a, now);
                    w.trim();
                    acked = true;
                }
            }
            Submessage::Data(d) => {
                let writer = Guid::new(src, d.writer_id);
                inner.remote_writer_asserted(&writer, now);
                for_readers(inner, d.reader_id, |st| {
                    // A DATA's payload is protected whole (#140).
                    #[cfg(feature = "security")]
                    if !st.decoded_fragments.is_empty() {
                        st.decoded_fragments.remove(&(writer, d.writer_sn));
                    }
                    data(st, writer, &d, r.timestamp)
                });
            }
            Submessage::DataFrag(d) => {
                let writer = Guid::new(src, d.writer_id);
                inner.remote_writer_asserted(&writer, now);
                // Other implementations protect the payload of each
                // DATA_FRAG on its own (#140).
                #[cfg(feature = "security")]
                let on_their_own = inner.security.is_some()
                    && inner
                        .spdp
                        .participant(&src)
                        .is_some_and(|p| protects_each_data_frag(p.vendor_id));
                for_readers(inner, d.reader_id, |st| {
                    #[cfg(feature = "security")]
                    let decoded;
                    #[cfg(feature = "security")]
                    let d = match &st.payload_security {
                        Some(sec) if on_their_own => {
                            let Some(plain) = sec.decode_fragments(
                                &writer,
                                &d.serialized_payload,
                                d.fragments_len(),
                            ) else {
                                return Vec::new();
                            };
                            decoded = DataFrag {
                                serialized_payload: plain.into(),
                                ..d.clone()
                            };
                            st.decoded_fragments.insert((writer, d.writer_sn));
                            &decoded
                        }
                        _ => &d,
                    };
                    #[cfg(not(feature = "security"))]
                    let d = &d;
                    data_frag(st, writer, d, r.timestamp)
                });
            }
            Submessage::HeartbeatFrag(h) => {
                let writer = Guid::new(src, h.writer_id);
                for_readers(inner, h.reader_id, |st| {
                    if let Some(rtps) = st.rtps.as_mut() {
                        rtps.handle_heartbeat_frag(writer, &h, now);
                    }
                    Vec::new()
                });
            }
            Submessage::NackFrag(n) => {
                if let Some(w) = inner.writers.get_mut(&Guid::new(local, n.writer_id)) {
                    w.rtps.handle_nackfrag(Guid::new(src, n.reader_id), &n, now);
                }
            }
            Submessage::Gap(gap) => {
                let writer = Guid::new(src, gap.writer_id);
                for_readers(inner, gap.reader_id, |st| match st.rtps.as_mut() {
                    Some(rtps) => rtps.handle_gap(writer, &gap),
                    None => Vec::new(),
                });
            }
            Submessage::Heartbeat(h) => {
                let writer = Guid::new(src, h.writer_id);
                if h.liveliness_flag {
                    // MANUAL_BY_TOPIC assert_liveliness (8.7.2.2.3).
                    inner.remote_writer_asserted(&writer, now);
                }
                for_readers(inner, h.reader_id, |st| match st.rtps.as_mut() {
                    Some(rtps) => rtps.handle_heartbeat(writer, &h, now),
                    None => Vec::new(),
                });
            }
            _ => {}
        }
    }
    acked
}

/// Takes the DATA `d` from `writer` into the reader `st`; returns the
/// changes that come out.
fn data(st: &mut ReaderState, writer: Guid, d: &Data, timestamp: Option<Time>) -> Vec<Change> {
    match st.rtps.as_mut() {
        Some(rtps) => rtps.handle_data(writer, d, timestamp),
        None => vec![Change {
            writer,
            sequence_number: d.writer_sn,
            inline_qos: d.inline_qos.clone(),
            payload: d.serialized_payload.clone(),
            timestamp,
        }],
    }
}

/// Takes the fragments in `d` from `writer` into the reader `st`; returns
/// the changes that are complete.
fn data_frag(
    st: &mut ReaderState,
    writer: Guid,
    d: &DataFrag,
    timestamp: Option<Time>,
) -> Vec<Change> {
    match st.rtps.as_mut() {
        Some(rtps) => rtps.handle_data_frag(writer, d, timestamp),
        // Best effort: the newest incomplete samples are kept, and only
        // those of matched writers.
        None if st.matched.contains(&writer) => {
            let limits = st.reassembly;
            st.fragments
                .entry(writer)
                .or_insert_with(|| Reassembler::new(limits, Keep::Highest))
                .add(writer, d, timestamp)
                .into_iter()
                .collect()
        }
        None => Vec::new(),
    }
}

/// After samples were taken from the reader `guid`: delivers the
/// changes its reliable reader held back for want of room (#112), and
/// returns the ACKNACKs that let their writers go on, to send without
/// the lock ([`Shared::send_all`]).
pub(crate) fn release_held(inner: &mut Inner, guid: &Guid) -> Vec<Outgoing> {
    let Some(st) = inner.readers.get_mut(guid) else {
        return Vec::new();
    };
    let room = st.samples.room();
    let Some(rtps) = st.rtps.as_mut() else {
        return Vec::new();
    };
    if room == Some(0) || !rtps.holds() {
        return Vec::new();
    }
    rtps.set_room(room);
    let now = Instant::now();
    let changes = rtps.release(now);
    let acks = rtps.poll(now);
    for c in changes {
        let Some(c) = st.incoming(c) else {
            continue;
        };
        let k = st.accept(c);
        if !k.is_empty() {
            inner.pending.push((*guid, k));
        }
    }
    acks
}

/// Runs `f` on the local readers a submessage is for (`reader_id`, or
/// every reader when it is `ENTITYID_UNKNOWN`) and keeps the changes it
/// returns.
fn for_readers(
    inner: &mut Inner,
    reader_id: EntityId,
    mut f: impl FnMut(&mut ReaderState) -> Vec<Change>,
) {
    for (rg, st) in inner.readers.iter_mut() {
        if reader_id != EntityId::UNKNOWN && reader_id != rg.entity_id {
            continue;
        }
        // A reliable KEEP_ALL reader at its `max_samples` holds back
        // what does not fit, unacknowledged, rather than rejecting it.
        let room = st.samples.room();
        if let Some(rtps) = st.rtps.as_mut() {
            rtps.set_room(room);
        }
        for c in f(st) {
            let Some(c) = st.incoming(c) else {
                continue;
            };
            let k = st.accept(c);
            if !k.is_empty() {
                inner.pending.push((*rg, k));
            }
        }
    }
}

#[cfg(test)]
mod padding_tests {
    use super::drop_missing_padding;

    #[test]
    fn padding_counted_but_not_sent_is_dropped() {
        // OpenDDS: "Hello, world!" (22 octets of data), 2 counted, none sent.
        let mut p = vec![0, 1, 0, 2, 1, 0, 0, 0, 14, 0, 0, 0];
        p.extend_from_slice(b"Hello, world!\0");
        let mut p = p.into();
        drop_missing_padding(&mut p);
        assert_eq!(p[3], 0);
        // The same with the 2 octets sent: kept as it is.
        let mut q = vec![0, 1, 0, 2, 1, 0, 0, 0, 14, 0, 0, 0];
        q.extend_from_slice(b"Hello, world!\0\0\0");
        let mut q = q.into();
        drop_missing_padding(&mut q);
        assert_eq!(q[3], 2);
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;

    #[test]
    fn properties_without_dds_sec_are_ignored() {
        let mut c = ParticipantConfig::new(0);
        c.set_properties([("some.vendor.thing", "1")]).unwrap();
        #[cfg(feature = "security")]
        assert!(c.security.is_none());
    }

    #[cfg(not(feature = "security"))]
    #[test]
    fn dds_sec_properties_need_the_feature() {
        let mut c = ParticipantConfig::new(0);
        let e = c
            .set_properties([("dds.sec.auth.identity_ca", "file:ca.pem")])
            .unwrap_err();
        assert!(matches!(e, Error::Unsupported(_)));
    }

    #[cfg(feature = "security")]
    #[test]
    fn dds_sec_properties_make_the_security_config() {
        let mut c = ParticipantConfig::new(0);
        let e = c
            .set_properties([("dds.sec.auth.identity_ca", "file:ca.pem")])
            .unwrap_err();
        assert!(e.to_string().contains("dds.sec.access.permissions"), "{e}");
        let props: Vec<(&str, String)> = SecurityConfig::PROPERTIES
            .iter()
            .map(|n| (*n, format!("file:{n}")))
            .collect();
        c.set_properties(props.iter().map(|(n, v)| (*n, v.as_str())))
            .unwrap();
        let s = c.security.unwrap();
        assert_eq!(s.identity_ca, "file:dds.sec.auth.identity_ca");
        assert_eq!(s.permissions, "file:dds.sec.access.permissions");
    }
}
