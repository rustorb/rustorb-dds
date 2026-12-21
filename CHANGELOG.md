# Changelog

The releases of rustorb-dds. From 0.2.0 on, the Rust crates (on
crates.io) and the Python package (`rustorb-dds` on PyPI), and from 0.3.0
on the NuGet package (`Rustorb.Dds`) and the gem (`rustorb-dds`), have one
version and one tag, `v<version>`; the Python package 0.1.0 alone was tagged
`python-v0.1.0`. See [docs/release.md](docs/release.md).

## [Unreleased]

### Added

- The example `ros2_typelookup` and the TypeLookup cases of
  interop/ros2.sh (`TYPELOOKUP_RMWS`), run with ROS 2 Lyrical (Fast DDS
  3.6) in the new CI job `ros2-lyrical` (#159). For Lyrical, whose demo
  talker and listener use `example_interfaces/msg/String`, the `ros2`
  and `ros2_node` examples take the type of `/chatter` from
  `ROS2_STRING_TYPE`, which interop/ros2.sh sets.
- LIFESPAN (#155) in the C ABI and the language bindings: `rdds_writer_qos`
  has `lifespan_duration` (infinite by default), C++ and Java have the
  policy `Lifespan` (writers and topics), .NET and Ruby `Lifespan`
  (writers), Python `Qos(lifespan=...)` (writers).
- Interop cases `-lifespan` with Cyclone DDS and Fast DDS, both ways: of
  three batches, the first expires in the writer's history before the
  reader comes, the second in the reader before it is taken.

### Fixed

- TypeLookup with Fast DDS 3.x (ROS 2 Lyrical and later) (#159): a
  request whose `instanceName` names the participant with another of its
  entities, as Fast DDS 3.x sends, is answered; and when a getTypes for
  MINIMAL identifiers is answered with COMPLETE TypeObjects, as Fast DDS
  3.x does, the MINIMAL TypeObjects are built from them and kept if they
  hash to the identifiers announced (the COMPLETE TypeObjects of the
  types the type depends on are asked for when missing). Endpoints with
  types that differ from Fast DDS 3.x's now resolve them; Fast DDS 3.6
  itself still matches only the same types.
- DDS Security: with the DH key agreement (`DH+MODP-2048-256`, which Fast
  DDS asks for when it starts the handshake), the shared secret is now
  hashed without the zero octets it may start with, as Fast DDS does. One
  handshake in 256 gave the two sides different key exchange keys, and
  they never matched (#167). A rustorb-dds of 0.5.0 or earlier and one of
  this version disagree the same way in one DH handshake in 256.

### Changed

- The C ABI is at version 2 (`RDDS_ABI_VERSION`): `rdds_writer_qos` has a
  new last field, `lifespan_duration`. The .NET and Ruby bindings refuse a
  library of version 1.
- interop/run.sh: past domain 200, the cases go on from domain 1, so that
  their ports stay below the ephemeral ports (61000 and up in CI).
- `RUSTORB_DDS_SECURITY_LOG` also traces the steps of each handshake and
  key exchange on standard error, and every 5 s what a remote participant
  not ready yet still lacks.
- Faster writes of small samples (#173). A writer asks its readers to
  acknowledge every 64 samples (was 16), or sooner once 1 MiB was sent or
  half the history of a reliable KEEP_ALL writer with resource limits is
  unacknowledged (`ASK_OCTETS` in rustorb-rtps). `write` spins briefly
  for the participant's lock before it sleeps on it, the participant's
  thread runs discovery and the timers only when something is due (and
  at least every 1 ms) rather than for each ACKNACK, and the writer's
  history no longer reallocates or walks itself whole on every write.
  Each write also makes fewer allocations when it builds and sends its
  message.

## [0.5.0] - 2026-12-08

### Added

- Loans of serialized samples (#170): `DataWriter<RawSample>::loan_raw`
  lends a payload in the writer's pool in shared memory (or on the heap),
  `write_raw_loaned` publishes it, and
  `DataReader<RawSample>::take_raw_loaned` reads the payloads in place
  where they are in a writer's pool. The value of each is aligned to 8.
  For the loaned messages of an rmw layer, whose messages of a fixed size
  can be their serialized form.
- `DataReader::set_content_filter` gives a reader a content filter,
  another one, or none after it was made, and `DataReader::content_filter`
  tells it (#165): for the subscriptions of ROS 2, whose filter can be set
  and removed at any time. Not in DDS, where the expression of a
  ContentFilteredTopic is fixed.
- For the services of an rmw layer (#163): `rpc::Request` has
  `source_timestamp`, `Requester::take_all_replies_with_time` gives each
  reply with its source timestamp, and `Replier::holds_requests` says
  whether requests wait for their requester's reply reader to be matched.
- rustorb-dds-ros2: `TypeLibrary::part` makes the type of a part of a
  service or an action (`pkg/srv/Name_Request`,
  `pkg/action/Name_SendGoal_Request`) from its definition as a message
  given with `add_text`, and such a part can be the type of a field of
  another (#163).
- rustorb-dds-ros2: more of the graph (#161). `GraphEndpoint::qos`
  (`EndpointQos`) has DEADLINE, LIFESPAN and LIVELINESS with RELIABILITY
  and DURABILITY (which were fields of `GraphEndpoint`), and HISTORY for
  the endpoints of this participant; `Node::register_endpoint` takes an
  `EndpointQos`. `GraphNode::enclave` is the enclave of the node's
  participant.
- `DiscoveredEndpoint` has `deadline`, `lifespan`, `liveliness` and
  `liveliness_lease`; `DomainParticipant::discovered_participant_user_data`
  gives the USER_DATA of a discovered participant (#161).
- `ParticipantConfig::type_information` (#159): turned off, the writers
  and readers of the participant announce no TypeInformation and match
  by the name of the type alone. `RosParticipant` turns it off: Fast DDS
  3 (ROS 2 Kilted and later) does not match an endpoint whose
  TypeInformation it cannot resolve to its own type, and ROS 2 names its
  types so that the name says the type.
- rustorb-dds-ros2: the ROS 2 graph (#156). `RosParticipant::graph`
  gives the nodes and the writers and readers with their nodes, from
  SEDP, from what the other participants write on `ros_discovery_info`
  (now read too) and from the participant's own; `Graph` answers the
  questions of ROS 2 (node names, topic and service names and types,
  publishers and subscriptions of a topic, servers and clients of a
  service, the same by node). `RosParticipant::graph_condition` tells
  when it may have changed. `Node::register_endpoint` counts an endpoint
  made otherwise as a node's.
- `DomainParticipant::set_discovery_condition` (#156): a GuardCondition
  set when a writer or reader of another participant is found, changed
  or gone.
- LIFESPAN (#155): `DataWriterQos::lifespan`. A sample is gone once the
  lifespan has passed since its source timestamp: from the history of the
  writer (not sent again, nor to a reader that comes later) and from the
  readers that did not take it. Announced in SEDP (`PID_LIFESPAN`), and
  taken from the announcements of other writers. Samples without data do
  not expire. Not yet in the C ABI and the language bindings.
- `DomainParticipant::create_raw_topic` and `RawSample` (#154): a topic of
  a type known at run time whose samples are passed already serialized
  (the encapsulation header and the value), for a layer that serializes
  by itself, such as a ROS 2 rmw (#157). Its endpoints match as those of
  `create_dynamic_topic` do. A writer refuses a sample whose header is of
  another data representation than its own; a reader gives each payload
  as it came.
- `rustorb_dds::keep_freed_memory()` (#152): with glibc, sets
  `M_MMAP_THRESHOLD` to 4 MiB and `M_TRIM_THRESHOLD` to 256 MiB, so that
  the process keeps the memory it frees. A reader taking batches of large
  samples and dropping them otherwise has glibc trim the top of the heap
  and fault on every page of the next batch, and falls further behind:
  reliable 256 KiB on Linux (i7-8700K) came at about 17 Gbit/s, about 34
  with it. It changes the whole process, so the library never calls it
  by itself; elsewhere it does nothing. `rustorb-dds-perf` calls it
  unless given `--default-malloc`.

### Fixed

- Found with the tests of rcl on rmw_rustorb (#168):
  - A sample that only tells of a change of the instance state (a writer
    lost its liveliness or is gone, a disposal) no longer pushes a value out
    of a KEEP_LAST history that was not taken yet: the depth counts the
    samples with a value.
  - A reader's DEADLINE keeps counting for an instance whose writers lost
    their liveliness and are still matched; it stopped with the liveliness.
  - `wait_for_acknowledgments`, `wait_for_subscriptions`,
    `wait_for_publications` and the other waits take `Duration::MAX`; they
    panicked on the overflow.
  - rustorb-dds-ros2: topic, node and namespace names with `__` are valid,
    as rmw's own checks have it; the graph left their topics out.
- Content filters compare a `float` member in single precision: `f =
  1.23456` was true of no sample, as no `float` is that `double` (#165).
- The first data of a TRANSIENT_LOCAL Fast DDS writer came only after
  its periodic HEARTBEAT, 3 s (#163): a ROS 2 node of rustorb-dds saw the
  nodes of rmw_fastrtps_cpp that late. Fast DDS writers answer the
  ACKNACK a reader sends when it matches them only when its set has base
  0, as that of Fast DDS readers; a reader now sends it so to Fast DDS
  writers (`ReliableReader::ask_from_zero`), and to any writer sends it
  again (after 50 ms, then twice as long each time, 6 times) until the
  first HEARTBEAT comes, for when the writer had not matched the reader
  yet.
- The reliable throughput of 1 MiB samples fell by a fifth after the
  buffers of large samples were reused (#148) (#150): the writer made and
  freed a buffer for each message of a sample's DATA_FRAGs, and glibc
  gave the top of the heap back to the system and took it again, about
  225 page faults for each sample. The buffers of the messages sent now
  go to a pool of their own (`rustorb_rtps::pool::messages`) and are
  written into again. Reliable 1 MiB on Linux (i7-8700K): 13.5 → 34.8
  Gbit/s (17.2 before #148); round trips unchanged.
- With DDS Security protecting the data, samples sent as DATA_FRAG
  (about 64 KiB or larger) were lost both ways between rustorb-dds and
  Cyclone DDS or Fast DDS (#140). Cyclone DDS 0.10 and Fast DDS 2.11
  protect the payload of each DATA_FRAG on its own, where rustorb-dds
  protected the whole sample before splitting it; the DDS Security
  specification does not say which (DDSSEC13-50). With a participant of
  another vendor (a vendor id other than rustorb-dds's), rustorb-dds now
  does as they do: it decodes the payload of each DATA_FRAG before
  putting the sample together, and splits the unprotected sample and
  encodes each DATA_FRAG's payload when it sends. Between rustorb-dds
  participants nothing changes, so earlier versions still get large
  protected samples.
  rustorb-rtps: `DataFrag` keeps a payload longer than its fragments
  whole instead of rejecting it (`DataFrag::fragments_len`), and
  `ReliableWriter::protect_fragments` takes a `frag::FragmentProtection`
  for one reader.

- A sample of 1 MiB took 2 to 3 times as long to go and come back when
  smaller samples had gone before it (#112): the buffers a sample is
  serialized into and put together in from DATA_FRAGs were made and freed
  for each sample, and glibc, depending on what it had freed before, gave
  them back to the system each time, so that every page faulted again
  (about 450 faults for each round trip). Buffers of 64 KiB or more now
  go to a small pool (at most 8 of them, 16 MiB in all) when the last
  sample sharing one goes, and the next sample of about that size takes
  one from there. 1 MiB round trips after 64 KiB ones: 2.2 to 3.4 ms →
  1.5 to 1.7 ms (container, median). This needs rustorb-cdr and
  rustorb-typesupport 0.8.1 (`Encoder::with_buffer`).

### Changed

- Reliable messages are up to 48 KiB, from 16 KiB
  (`WriterConfig::max_message_size`): a sample sent in DATA_FRAGs goes in
  a third as many datagrams (#112). Round trips (container, UDP, median):
  64 KiB 180 → 138 µs, 256 KiB 440 → 318 µs, 1 MiB 1.57 → 1.18 ms;
  reliable throughput of 256 KiB samples 15.6 → 23.9 Gbit/s.
- A reliable KEEP_ALL reader with `max_samples` no longer rejects (and so
  loses) the samples that do not fit: it holds them back without
  acknowledging them until the application takes some, and the writer
  waits as for any reader that has not acknowledged (DDS 1.4, 2.2.3.19)
  (#112). `rustorb-dds-perf sub` uses such a reader (1000 samples) when
  reliable too, so that a sub slower than its pub no longer grows without
  bound (over 1 GiB with 256 KiB samples).

- With shared memory, `DataWriter::write` puts a sample serialized in
  16 KiB or more into a slot of the writer's pool, as for a loaned
  sample, when the writer would send loaned samples by reference (every
  reader of this participant or reached by shared memory, VOLATILE, no
  DDS Security): the readers read it there, instead of it going through
  each reader's ring in 4 KiB fragments. A 64 KiB round trip over shared
  memory on Linux goes from about 118 µs to 59 µs, 1 MiB from 2.0 ms to
  0.42 ms (#112). A writer's pool now holds at most about 64 MiB, and
  takes its slots in turn, so that a reader that is behind still finds a
  sample the writer has let go.
- Writers make each message at its full size at once, instead of growing
  its buffer as it fills: a best-effort writer of 256 KiB samples sends
  about twice as fast (#141).
- The maps every sample goes through (a participant's writers and
  readers, the readers and writers a reliable writer or reader matched,
  the changes of a writer, a reader's last sequence number of each
  writer) hash with a cheap multiply-rotate hasher instead of SipHash
  (`rustorb_rtps::fasthash`): a 32-octet round trip takes about 30 %
  fewer user-space instructions on each side (#111).
- rustorb-cdr, rustorb-typesupport and rustorb-core (rustorb-dds-corba)
  0.6 -> 0.8. With rustorb-typesupport 0.8 an array of a primitive type is
  written and read in one go instead of an element at a time
  (rustorb/rustorb#216, #112); the octets on the wire are the same.
- A reliable reader asks a RustDDS writer (vendor id `0x0112`) for a
  change with fragments missing as a whole, in the ACKNACK, instead of
  for the fragments with NACK_FRAG, and while changes keep coming does not
  ask for those beyond the highest one that came: RustDDS 0.15 sends again
  the fragments of a NACK_FRAG at about 8 KiB every 10 ms but whole
  changes at full speed, and announces in its HEARTBEATs changes it has
  not sent yet (`ReliableReader::ask_whole_changes`, #127).
- On Linux, a UDP receive thread takes a burst of small datagrams up to
  16 at a time (`recvmmsg`), so that a socket fills more slowly during a
  burst of small DATA_FRAGs (#127).
- `WriterProxy::missing` (what an ACKNACK asks for) goes over the changes
  held once, instead of once for each sequence number (#127).
- DDS Security: on x86-64 processors with AVX-512 VAES and VPCLMULQDQ,
  AES-GCM's counter mode and GHASH take sixteen blocks at a time (the
  round keys expanded with AES-NI), and a payload or submessage is
  decrypted straight from the received octets instead of from a copy.
  AES-256-GCM of 64 KiB went from 13.6 to 7.0 µs and GMAC from 4.8 to
  3.4 µs; reliable 64 KiB throughput with encryption went from 5.7 to
  6.5–7.1 Gbit/s in the container, at or above Cyclone DDS's (#119).
- DDS Security: with VAES and VPCLMULQDQ, AES-GCM encrypts and decrypts
  in one pass over the data, GHASH of each 256 octets taken as they are
  encrypted or before they are decrypted, and a sealed payload or
  submessage is written straight into the message being built; AES-GMAC
  checks or signs as it copies. Before, the data was copied, encrypted and
  hashed in separate passes. AES-256-GCM of 64 KiB of data not in the
  cache went from 11.0 to 7.8 µs (#119).

## [0.4.0] - 2026-11-29

Before 1.0 a minor version may change the API: this one changes some
signatures of `rustorb-rtps` (`SerializedPayload::bytes`,
`DataFrag::serialized_payload`, `UdpTransport::open_with`, `injector`,
`ShmTransport::open`) and what `get_key_value` gives on a keyless topic.
It adds the crate `rustorb-dds-ros2`.

### Added

- The crate `rustorb-dds-ros2`, the ROS 2 layer (docs/ros2.md,
  OpenJUIZ/juiz#666): ROS 2 names and their DDS names, `.msg` and `.srv`
  files as DynamicTypes with their RIHS01 type hashes (REP-2011), the QoS
  profiles by name, the `key=value;` entries of USER_DATA, nodes announced
  on `ros_discovery_info`, and messages as trees of named values checked
  against their types. interop/ros2.sh compares the hashes with those
  ROS 2 Jazzy ships and tries the nodes with `ros2 node list`, `ros2
  topic info -v`, `echo` and `pub`.
- `DomainParticipant::discovered_publications`, `discovered_subscriptions`
  and `discovered_endpoint`: the writers and readers of other
  participants, with their USER_DATA (`DiscoveredEndpoint`), for instance
  of the writer of a sample (`SampleInfo::writer`).

- Performance measurements (#100): `rustorb-dds-perf` (round-trip latency
  and throughput in the manner of ddsperf, over UDP, shared memory or
  loaned samples), the same program for Cyclone DDS and Fast DDS in
  `bench/`, `bench/run.py` and `bench/report.py`, and the first results
  in docs/benchmark.md (#101 to #105, #109).
- Discovery measurements (#106): the `disc` mode of `rustorb-dds-perf`
  and of the Cyclone DDS and Fast DDS programs, and `bench/discovery.py`,
  which starts N participants at once (alone or mixed with another
  implementation) and gives the time until all matched, CPU time, memory
  and the UDP traffic; the results are in docs/benchmark.md.
- DDS Security measurements (#107): `bench/run.py --security` and
  `bench/discovery.py --security` with `none`, `auth` (authentication
  and access control, nothing protected), `sign` and `encrypt`, for
  rustorb-dds, Cyclone DDS and Fast DDS; `interop/security/gen.sh` takes
  the protection kind of discovery, liveliness, metadata and data as a
  third argument and writes `peer.properties`. The Fast DDS program
  starts from the default participant QoS of its XML profiles.
- Language binding measurements (#107): `bench/bindings.py` and a ping
  in C++, Java, .NET, Python and Ruby (`bench/bindings/`) against the
  Rust `rustorb-dds-perf pong`; the results are in docs/benchmark.md.
- OpenDDS and RustDDS measurements (#108): the same program for OpenDDS
  3.31 (`bench/opendds`, built in the OpenDDS image, measured by the CI
  job `bench-opendds`) and RustDDS 0.15.1 (`bench/rustdds`, a crate of
  its own outside the workspace); `bench/run.py --max-rss-mib` stops a
  side whose resident set grows past the limit (3 GiB by default) and
  reports the run as killed for memory.

### Changed

- The HEARTBEATs to an OpenDDS reader keep their first sequence number
  at the start of the reader's range (`ReliableWriter::steady_heartbeat_first`);
  a change no longer kept that it asks for is answered with a GAP.
  OpenDDS 3.31 handles a HEARTBEAT in time proportional to its first
  sequence number, so the reliable round trip of 64 KiB with an OpenDDS
  pong grew from about 400 µs to 1,700 µs in 12 s, and 10% of those of
  1 KiB took 1.5 ms or more (#124).
- A reliable reader acknowledges what came when it is deleted, as when
  its participant is deleted: OpenDDS's `wait_for_acknowledgments`
  waited for a reader deleted before its participant.
- A reliable writer sends a HEARTBEAT only when it asks its readers to
  answer, not after every change, and asks a reader that has not answered
  yet again only `acknowledgment_batch` changes later, not with each
  change. OpenDDS answers a HEARTBEAT up to 10 ms later (its
  `send_delay`) and handles each one on the path of the data, so the
  writer used to ask with nearly every change and the reliable round
  trip with an OpenDDS pong was 699 µs at 32 B and 1,834 µs at 1 KiB
  (#124).
- The receive thread handles a user datagram of 8 KiB or more at once
  even when others wait behind it: the reliable round trip of 64 KiB
  went from about 206 to 172 µs with 20% less CPU (#112).
- A reliable KEEP_ALL writer with more than 2 MiB its readers have not
  acknowledged waits for acknowledgments before it writes, up to
  `max_blocking_time`, and then writes anyway. A fast writer used to
  send more than a reader's socket holds: tens of thousands of
  datagrams were dropped in 5 s and sent again. Reliable UDP throughput
  of 64 KiB samples went from about 6 to 12 Gbit/s and of 256 KiB from
  about 8.5 to 11.5 Gbit/s, as Cyclone DDS 0.10.4 on the same machine
  (13 Gbit/s), with no drops (#112).
- `ReliableWriter::unacknowledged_octets`: the octets of the changes
  that some reliable reader has not acknowledged.
- The reassembly of a fragmented sample no longer fills its buffer with
  zeros first, and a typed writer sizes the buffer of a sample from the
  last one it wrote (#112).
- Payloads are shared rather than copied: `SerializedPayload::bytes`
  and `DataFrag::serialized_payload` are a new `rustorb_rtps::Octets`
  (a shared, immutable buffer and a range; `From<Vec<u8>>`, `Deref` to
  `[u8]`). A received DATA or DATA_FRAG is a slice of its datagram
  (`Message::parse_shared`, `receiver::receive_shared`), the DATA_FRAGs
  of a change are slices of it, and a writer's history shares a sample
  with its local readers. The reliable round trip of 256 KiB went from
  about 575 to 500 µs, 512 KiB from 1,060 to 890 µs and 1 MiB from
  2,770 to 1,690 µs (Cyclone DDS 0.10.4 on the same machine: 596, 985,
  2,096 µs) (#112).
- A shared memory send to a full ring wakes the receiver and waits up to
  5 ms for room before it drops the message, and the receiver frees each
  message as it reads it. Reliable SHM throughput of 256 KiB went from
  7.6 to 11.3 Gbit/s, above UDP at every size (#112).
- `DataWriter::loan_sample` of a reliable writer whose pool slots are
  all held asks its readers for acknowledgments and waits up to
  `max_blocking_time` for a slot, instead of falling back to a heap
  sample at once. Reliable loaned 256 KiB samples went from about 1.3
  to 200 Gbit/s and 1 MiB from 1.6 to 800 Gbit/s, where they had fallen
  back to the heap and serialization most of the time (#112).
- SPDP no longer announces a `defaultMulticastLocatorList` unless
  `ParticipantConfig::user_multicast` is set (a new field, false by
  default): remote writers send user data to this participant by
  unicast. RustDDS sent to rustorb-dds readers by multicast whenever it
  was offered, in 1.3 KiB datagrams through multicast loopback; the
  reliable round trip of 64 KiB with RustDDS went from about 1,000–1,300
  µs to 520 µs, as between two RustDDS participants (#125).
- A reliable writer sends repairs at most `WriterConfig::max_repair_size`
  octets at a time (64 KiB by default) and the rest
  `WriterConfig::repair_interval` later (1 ms), oldest first; a change
  both in an ACKNACK and in a NACK_FRAG is sent again only in the
  fragments the NACK_FRAG asks for. A RustDDS reader, whose socket
  buffer is smaller than a burst of repairs of large samples, lost the
  same part of every burst and stopped receiving: reliable 256 KiB
  samples from rustorb-dds to RustDDS went from 0–4,700 to about 26,000
  in 5 s, and 1 MiB to Cyclone DDS from about 3,000 to 5,000 (#125).
- The datagrams received and not yet handled are at most
  `rustorb_rtps::udp::INCOMING_CAPACITY` (1024): when the participant's
  thread falls behind, the receive threads wait and the kernel drops what
  the sockets cannot hold, instead of the queue growing without end
  (#110). `UdpTransport::injector` and `ShmTransport::open` take a
  `SyncSender`.
- User traffic is handled on the thread that received it (UDP or shared
  memory) rather than handed to the participant's thread, when it comes
  alone and nothing received before it is still waiting; a burst still
  goes to the participant's thread. The readers' waiters and listeners
  are told of new data before what is due is sent (an ACKNACK, say).
  The round trip of a small reliable sample went from about 123 µs to
  85 µs in the container (#111).
  `UdpTransport::open_with` takes a `UserHandler`; `injector` gives a
  `Sink`, which `ShmTransport::open` takes; `Incoming::handled` says how
  many user datagrams were handled.
- A writer of the participant asks its reliable readers to acknowledge
  every 16 samples, and 1 ms after the last one, rather than with each
  sample: the HEARTBEAT sent with the others has the final flag set. A blocked write and
  `wait_for_acknowledgments` ask at once. Reliable throughput of 256-octet
  samples went from about 156 to 241 Mbit/s in the container (#111,
  #113). `WriterConfig` has `acknowledgment_batch` (1 by default, as
  before) and `acknowledgment_delay`; `ReliableWriter` has
  `request_acknowledgment`.
- `rustorb-dds-perf --listener` (ping, pong) answers in the reader's
  listener, as Cyclone DDS's `ddsperf` does, and `bench/run.py` has it as
  the latency-only peer `rustorb-listener`. The round trip of 32 octets
  went from 85 µs (WaitSet) to 51 µs in the container (#111).
- Large samples (#112): the HEARTBEAT sent after a change goes in the same
  message as long as the transport carries it, instead of a second
  datagram for a change of about 16 KiB; on Linux, a UDP datagram is
  received straight into a buffer of its size rather than copied out of
  the receive buffer; a received value moves into the reader without a
  copy, and a reader of a keyless topic no longer keeps a copy of the last
  value (so `get_key_value` gives `None` on a keyless topic, as it did for
  loaned samples). The reliable round trip of 16 KiB went from about 160
  to 105 µs, and of 256 KiB from about 600 to 550 µs, in the container.
- Discovery is faster (#106). The participant's first SPDP announcement,
  and its answer to a new participant, go out at once rather than at the
  thread's next wake-up (up to 50 ms); the SEDP writers send a HEARTBEAT
  every 100 ms (was 1 s) while something is not acknowledged; and a
  reliable reader's first ACKNACK to a newly matched writer asks for a
  HEARTBEAT (final flag clear), so what the writer sent before the reader
  knew it is asked for at once. In the container, 10 participants started
  together all matched in about 30 ms instead of about 1 s.
  `SedpConfig::default()` has the 100 ms period; `Spdp::next_deadline`
  is now when an announcement is due.
- `DynamicData` keeps a sequence or an array of octets (`byte`,
  `uint8`) as bytes, not as one `DynamicData` per element, and reads,
  writes, compares and copies it (`get/set_byte_values`,
  `get/set_uint8_values`, CDR) all at once; it becomes one value per
  element only when one is borrowed for change (`loan_value`). The
  bindings, which pass samples as `DynamicData`, round-trip 64 KiB of
  octets in about 0.2 ms instead of 6 to 8 ms; Python converts `bytes`
  in one step too (#120).
- DDS Security is faster for large samples (#119). AES-GCM and AES-GMAC
  are now `rustorb-dds-security`'s own (src/gcm.rs, on RustCrypto's
  `aes`, `ctr` and, without PCLMULQDQ, `ghash`): GHASH multiplies eight
  blocks before each reduction on x86-64, 64 KiB in about 7 µs instead
  of 43. A message is copied only from its first protected submessage,
  and payloads and submessages are sealed where they lie. In the
  container, the 64 KiB round trip with data and metadata signed went
  from about 650 to 360 µs (Cyclone DDS 450), encrypted from about 800 to
  550 µs (Cyclone DDS 450). `aes-gcm` is now only a dev-dependency.
- Deleting a participant makes its reliable readers acknowledge what
  came at once, rather than only in answer to the writers' next
  HEARTBEAT: an OpenDDS writer waiting for acknowledgments was left
  waiting for a reader that took its samples and left right away
  (`opendds-v2-to-rustorb-v1-mutable` failed once in CI).
  `ReliableReader::acknowledge_now` does it.
- A reliable writer sends a HEARTBEAT to a newly matched reliable reader
  at once, even with nothing written, rather than only when the reader's
  first ACKNACK asks for one. An OpenDDS reader whose first ACKNACK was
  lost could otherwise get a large sample's fragments before any
  HEARTBEAT, drop them, and deliver the next sample first (seen once in
  the `rustorb-to-opendds-large` interop case, which drops one in five
  received datagrams).
- DDS Security: a handshake request that comes before the requester's
  SPDP announcement is kept (the last one of each participant, for at
  most 256 participants) and answered once the participant is
  discovered, rather than dropped and left for the requester to send
  again 500 ms later. With 10 participants started together, all
  authenticated and matched in about 90 ms instead of about 520 ms in the
  container (#107).
- A read or take with `max_samples` costs in proportion to `max_samples`,
  not to the samples in the reader (#110).
- The sub of `rustorb-dds-perf` takes 256 samples at a time (as the
  Cyclone DDS program does), and the best-effort sub of all three
  programs keeps at most 1000 samples not yet taken (KEEP_ALL with
  `max_samples`): one slower than its pub loses samples instead of
  keeping them all (#110).

- The NuGet package `Rustorb.Dds` depends on rustorb's `Rustorb.Types`
  (0.7.1), the `Omg.Types` (`ISequence<T>`, `Sequence<T>`) that the code
  of `rustorb-idl -bcsharp -Wbdds_only` uses for sequences, without CORBA.
  The tests no longer reference `Rustorb` (#98).

### Fixed

- A message to a remote reader or writer goes to one of its UDP unicast
  locators, not to all of them: to a loopback locator when the remote
  participant is on the same host, and never to another host's loopback
  (`rustorb_rtps::udp::select_unicast`). RustDDS advertises 127.0.0.1 as
  well as its own address, got every message twice, and stopped
  reassembling 64 KiB samples after 128 of them (#108).
- A listener that holds an entity of its own participant (a reader's
  listener that writes back with a writer, say) is dropped with no lock
  held: deleting the reader or writer, or replacing the listener, no
  longer hangs (#117).
- A writer faster than its reader no longer fails with "the shared
  memory buffer is full" once the reader's ring is full: the message is
  lost on the way like a datagram, and reliable readers get it again
  (#101).

## [0.3.0] - 2026-11-24

The first release of the .NET binding (NuGet `Rustorb.Dds`) and the Ruby
binding (gem `rustorb-dds`), and of prebuilt `librustorb_dds_ffi` archives
(D7, #90).

### Added

- Pre-shared key (PSK) protection of RTPS messages (#84, DDS Security
  1.2): `ParticipantConfig::psk` (`PskConfig`) or the properties
  `dds.sec.crypto.rtps_psk_secret_passphrase`, `..._extra`,
  `dds.sec.crypto.rtps_psk_symmetric_cipher_algorithm` and
  `dds.sec.access.rtps_psk_protection_kind`. Alone, they are the PSK
  plugins (DDS:Auth:PSK, DDS:Access:PSK, DDS:Crypto:PSK): every RTPS
  message, discovery included, is signed or encrypted with keys derived
  from the passphrase (10.5.2.1.3). With the builtin plugins, the
  governance's `rtps_psk_protection_kind` protects the messages the
  participant key does not, the bootstrapping ones first. The SRTPS
  messages with the AdditionalAuthenticatedData flag are decoded too.
  See [docs/security.md](docs/security.md).

- The .NET binding (#93): `dotnet/src/Rustorb.Dds` (the NuGet package
  `Rustorb.Dds`, .NET 8), the structure of the DDS Java 5 PSM in C#
  (`Omg.Dds.Domain`, `.Pub`, `.Sub`, `.Topic`, `.Core`, `.Core.Policy`,
  `.Core.Status`) on the C ABI through P/Invoke (`LibraryImport`,
  generated from `dds.h` by `dotnet/tools/gen-pinvoke.py`): participants,
  topics and content filtered topics, writers and readers, keyed
  instances, QoS as immutable records, listeners, conditions and wait
  sets, DDS Security through the Property QoS. Types come from
  `rustorb-idl -bcsharp -Wbdds_only` (rustorb/rustorb-idl#18). xUnit tests,
  the examples `HelloWorld` and `Keyed`, the .NET cases of
  `interop/run.sh`, and the CI job `dotnet` (Linux, macOS, Windows).
  See [docs/dotnet.md](docs/dotnet.md).
- The Ruby binding (#92): the gem `rustorb-dds` (`ruby/`, Ruby 3.0 or
  newer), the structure of the DDS C++ PSM in Ruby (`DDS::Domain`,
  `DDS::Pub`, `DDS::Sub`, `DDS::Topic`, `DDS::Core`, `DDS::Core::Policy`,
  `DDS::Core::Status`) as a C extension that links `librustorb_dds_ffi`
  statically, in the shape of rustorb's `rustorb` gem: participants,
  topics and content filtered topics, writers and readers, keyed
  instances, QoS, listeners, conditions and wait sets, DDS Security
  through the Property QoS. Blocking calls release the GVL; listeners run
  on Ruby threads. Types come from `rustorb-idl -bruby -Wbdds_only`
  (rustorb/rustorb-idl#17). minitest tests, the examples `hello_world.rb`
  and `keyed.rb`, the Ruby cases of `interop/run.sh`, and the CI job
  `ruby` (Linux and macOS). See [docs/ruby.md](docs/ruby.md).
- Prebuilt C ABI (#91): the release attaches
  `rustorb-dds-native-<version>-<platform>`, `librustorb_dds_ffi` shared
  and static with `rustorb/dds.h`, for Linux x86_64 and aarch64 (glibc
  2.28), macOS arm64 and x86_64 and Windows x64, for the NuGet package
  and the gem (docs/c-abi.md).
- Release of the .NET and Ruby bindings (#94): the release workflow builds
  the NuGet package `Rustorb.Dds` (with `librustorb_dds_ffi` of each
  platform in `runtimes/<rid>/native`) and the gem `rustorb-dds` (with
  `librustorb_dds_ffi.a` of each platform in `vendor/`), runs a program
  with each, attaches them to the GitHub Release and publishes them to
  nuget.org and RubyGems (environments `nuget` and `rubygems`, see
  docs/release.md). `tools/set-version.py` sets their versions too.

## [0.2.0] - 2026-11-16

The first release of the Rust crates on crates.io: `rustorb-dds`,
`rustorb-rtps`, `rustorb-xtypes`, `rustorb-dds-security`,
`rustorb-dds-corba` and `rustorb-dds-ffi` (#75).

### Added

- Loaned samples (zero-copy) through shared memory (#74), a rustorb API
  in the style of Cyclone DDS's loans, for types of a fixed size that
  implement the new unsafe trait `PlainType` (`#[repr(C)]` plain data
  whose layout is its serialized form; the primitives and arrays of them
  do). `DataWriter::loan_sample` lends a sample in the writer's pool in
  shared memory (`WriteLoan`), `DataWriter::write_loaned` publishes it,
  and `DataReader::take_loaned`, `read_loaned` and `take_loaned_max`
  return `ReadLoan`s, which read the sample in place. A slot is used
  again once the writer's history no longer has it and every reader has
  dropped it. The sample goes by reference (a 20-octet payload naming its
  slot) only to readers of this participant or reached by shared memory,
  from a VOLATILE writer without DDS Security; otherwise it is copied (and,
  without a pool, serialized). The writer checks the layout on the first
  loaned sample. For a 1 MiB sample, write and take between two
  participants take about 0.07 ms against 12 ms. In rustorb-rtps:
  `shm::Pool`, `PoolSlot`, `PoolLoan`, `Pools` and
  `ShmTransport::create_pool`, `pools` and `reaches`.

- DDS Security: OCSP (RFC 6960; DDS Security 1.2, 10.3.2.5 and 10.3.3,
  #73). `SecurityConfig::ocsp` (`OcspOptions`), or the properties
  `rustorb.dds.sec.auth.ocsp` (a responder URL, or `aia`),
  `.ocsp_timeout` and `.ocsp_refresh`. The participant must be good to
  start, staples its response to its handshake messages (`ocsp_status`),
  and checks its peers: by their stapled response, or else by asking the
  responder. The statuses are asked again every refresh period, and a peer
  found revoked is revoked as `revoke_participant` does. Stapled responses
  are taken even with OCSP off. In rustorb-dds-security: the `ocsp`
  module, `IdentityOptions::ocsp`, `Identity::verify_peer_with`, and a new
  `ocsp` parameter of `Identity::from_uris_with`.

- DDS Security: identity revocation and key revision (DDS Security 1.2,
  9.3.2.12.2, 9.5.1.6 and 9.8.9.5, #73).
  `DomainParticipant::revoke_participant` ends the communication with an
  authenticated participant and refuses its certificate from then on;
  with `<enable_key_revision>` in the governance it also revises the keys.
  `DomainParticipant::revise_keys` revises the key material of the
  participant and its endpoints (not the volatile ones), sends it to the
  matched participants and uses it once they acknowledge it or after 2 s.
  In rustorb-dds-security, `KeyMaterial::revision` (the first three octets
  of the transformation kind), `KeyMaterial::revised`,
  `Encoder::set_key_material` and `Decoder::add_revision` (the last 8
  revisions are kept); `Encoder::key_material` and `Decoder::key_material`
  now return the key material by value. `DomainRule::enable_key_revision`
  is read from the governance.

- DDS Security: data tagging, DDS:Tagging:DDS_Discovery (DDS Security
  1.2, 9.7, #73). `DataWriterQos::data_tags` and `DataReaderQos::data_tags`
  are announced as `PID_DATA_TAGS` (`EndpointData::data_tags` in
  rustorb-rtps). The `<data_tags>` of the permissions are checked when a
  local endpoint is created and when a remote one is matched
  (`Grant::allows_tagged` in rustorb-dds-security).

- DDS Security: the builtin logging plugin, DDS:Logging:DDS_LogTopic (DDS
  Security 1.2, 9.6 and 10.6, #73). `SecurityConfig::logging`
  (`security_log::LogOptions`), or the properties
  `dds.sec.log.builtin.DDS_LogTopic.logging_level`, `.log_file` and
  `.distribute`. It logs authentication and access control events to a
  file and/or publishes them on `DDS:Security:LogTopicV2`
  (`BuiltinLoggingTypeV2`). That topic gets the builtin rule of 10.6: anyone
  may write, reading needs a grant. See [docs/security.md](docs/security.md).

- DDS Security: encrypted private keys and CRLs (#73). `SecurityConfig`
  has two new fields, `password` and `crl`.
  - `dds.sec.auth.password` (`SecurityConfig::password`) decrypts the
    private key: PKCS #8 `ENCRYPTED PRIVATE KEY`, or PEM with `DEK-Info`
    (AES-CBC). The password can also come from `?password=` in the
    `file:` URI of the key.
  - `rustorb.dds.sec.auth.crl` (`SecurityConfig::crl`) gives CRLs of the
    identity CA. A revoked certificate fails authentication, this
    participant's or a peer's.

  See [docs/security.md](docs/security.md).

- The rest of DDS-RPC 1.0 (#72):
  - The function-call style: rustorb-idl (`-brust -Wbdds_only -Wbxtypes`)
    writes a trait, `<I>Client` and `<I>Server<S>` for each `@DDSService`
    interface, over the Enhanced Service Mapping, with `RpcError` and
    `GENERATED_CODE_VERSION_1` of `rustorb_dds::rpc`.
  - The Basic Service Mapping: `RequestHeader`, `ReplyHeader` and
    `RemoteExceptionCode` (`rustorb_dds::rpc::idl`, from `DdsRpc.idl`),
    the traits `BasicRequest` and `BasicReply`, and `Requester::basic` and
    `Replier::basic`, which correlate by the headers and honour the
    instance name. The requester reads the replies through a content
    filtered topic on the header.
  - Topic aliases (`PID_TOPIC_ALIASES`): announced from
    `RpcConfig::request_topic_aliases` and `reply_topic_aliases`, read, and
    used in matching, so that a client of a base interface finds a service
    of a derived one.
  - A replier sends a reply only to the reply reader of the requester that
    asked. The others get a GAP (`WriteParams::directed_to`,
    `ReliableWriter::direct` in rustorb-rtps).

  See [docs/rpc.md](docs/rpc.md).

- TRANSIENT and PERSISTENT durability, with DURABILITY_SERVICE (DDS 1.4,
  2.2.3.4 and 2.2.3.5, #71): a deleted TRANSIENT or PERSISTENT writer
  stays with its participant, which keeps what its DURABILITY_SERVICE
  allows and sends it to late readers; a PERSISTENT writer also keeps its
  changes in a file, which a PERSISTENT writer of the same topic and type
  created later takes up, also after a restart. `DurabilityService` and
  `ParticipantConfig::persistence_directory` (or the property
  `rustorb.dds.persistence.directory`, or `RUSTORB_DDS_PERSISTENCE_DIR`);
  `service_*` in `rdds_writer_qos`, `Qos` in Python,
  `dds::core::policy::DurabilityService` in C++ and `DurabilityService`
  in Java. See [docs/durability.md](docs/durability.md).

- Recursive types (DDS-XTypes 1.3, 7.3.4.8 and 7.3.4.9, #70): a type
  that uses itself through a sequence, a map or an optional member, made
  with `Type::forward` and `Type::define` in Rust, `rdds_type_forward`
  and `rdds_type_define` in the C ABI, and the name of the type as a
  string in Python. Their TypeObjects are identified by their strongly
  connected component (SCC identifiers), which TypeLookup serves and
  resolves as a whole, so a reader learns such a type from the network.
- Bitset types (#70): `BitsetType` with its TypeObjects, DynamicData of
  its fields and its serialization as the smallest unsigned integer that
  holds its bits; `rdds_bitset_builder_*` in the C ABI (one integer in
  the sample streams) and `@dds.bitset` with `dds.bitfield` in Python.
- Annotation types (#70): `AnnotationType` with its TypeObjects both ways
  and its DynamicType (members with their defaults); its DynamicData is
  not serialized.

- DDS Security from the PROPERTY of the participant QoS (DDS Security
  1.2, 7.2.5, #69): the six `dds.sec.*` properties in
  `ParticipantConfig::set_properties` in Rust, `property` of
  `rdds_participant_qos` in the C ABI (built with `security` by
  default), `dds::core::policy::Property` in C++, `Property` in Java and
  `properties` of `DomainParticipant` in Python. The `hello_world`
  examples of C++ and Python read `RUSTORB_DDS_SECURITY` as the Rust one
  does, with new `-secure` interop cases.
- The secure SPDP endpoints (`DCPSParticipantsSecure`, DDS Security 1.2,
  7.5.1.6, #69): with discovery protection, authenticated participants
  exchange their data and the deletion of a participant there, and
  changes and disposes of them on plain SPDP are ignored.
- Interoperability tests with OpenDDS 3.31 (`interop/run.sh opendds`, in
  Docker, and the CI job `opendds`, #68): best effort, reliable,
  transient-local, large samples, keyed instances, XCDR2, type evolution
  and TypeLookup, from Rust, Python, C++ and Java.
- `max_samples` for takes as well as reads (DDS 1.4, 2.2.2.5.3.8, #67):
  `DataReader::max_samples(n)` in Rust gives the first `n` samples to
  arrive and leaves the others as they were; `max_samples` of
  `rdds_reader_select` and `rdds_reader_select_w_condition` in the C ABI
  (a new argument), `Selector::max_samples` with `take` in C++,
  `maxSamples` with `take` in Java and `max_samples` in Python. A read
  with a limit no longer marks the samples beyond it read.
- Listeners of participants, publishers, subscribers and topics (DDS 1.4,
  2.2.4.3, #66): a status that an entity's own listener does not take
  goes to its publisher's or subscriber's listener, then to the
  participant's; new data goes first to `on_data_on_readers`, and
  `Subscriber::notify_datareaders` hands it to the readers' listeners.
  INCONSISTENT_TOPIC goes to the topic's listener, else the
  participant's. In Rust, the C ABI, C++, Java and Python.
- DDS Security 1.2 (feature `security`, off by default; docs/security.md,
  #59): the builtin plugins written from the specification with RustCrypto
  in the new crate `rustorb-dds-security`: authentication (DDS:Auth:PKI-DH,
  EC P-256 and RSA certificates, DH and ECDH), access control
  (DDS:Access:Permissions, signed governance and permissions documents)
  and cryptography (DDS:Crypto:AES-GCM-GMAC), with the secure SEDP and WLP
  endpoints. `ParticipantConfig::security` takes a `SecurityConfig`. It
  works with Cyclone DDS 0.10 and Fast DDS 2.11 with their security on
  (the `-secure` cases of `interop/run.sh`).
- A shared memory transport between participants of rustorb-dds on one
  host (feature `shm`, on by default; Linux, macOS and Windows): a ring
  buffer in a mapped file of `/dev/shm` (else the temporary directory)
  per participant and a loopback UDP port to wake it, announced in SPDP with locators of a vendor kind; UDP with other
  implementations and other hosts. `ParticipantConfig::shared_memory`
  turns it off (docs/shm.md, #58).
- Requests and replies over DDS (DDS-RPC 1.0, the request/reply style):
  `rpc::Requester` and `rpc::Replier`, with the related sample identity
  sent in-line (`PID_RELATED_SAMPLE_IDENTITY`, also in
  `SampleInfo::related_sample_identity` and `DataWriter::write_w_params`),
  the writer and reader of each side announced as a pair in SEDP
  (`PID_RELATED_ENTITY_GUID`, `PID_SERVICE_INSTANCE_NAME`), and the
  enhanced service discovery rules (7.6.2.2). They work with ROS 2
  services (rmw_fastrtps_cpp) both ways: the example `ros2_service` and
  the new cases of `interop/ros2.sh`. In the C ABI (`rdds_requester`,
  `rdds_replier`), C++ (`dds::rpc`), Java (`Requester`, `Replier`) and
  Python too (docs/rpc.md, #57).
- Content filtered topics (DDS 1.4, 2.2.2.3.3): the filter expressions
  of DDS 1.4, Annex B (`ContentFilter` in `rustorb-xtypes`, on
  DynamicData), `DomainParticipant::create_contentfilteredtopic`,
  `ContentFilteredTopic::set_expression_parameters`, and readers of them
  through `TopicDescription`. The readers drop the samples that do not
  pass and announce their filter in SEDP (`PID_CONTENT_FILTER_PROPERTY`,
  DDSI-RTPS 2.5, 8.7.3.1). The type must be registered. In the C ABI
  (`rdds_cftopic`), C++ (`dds::topic::ContentFilteredTopic`,
  `dds::topic::Filter`), Java (`ContentFilteredTopic`) and Python too.
  `interop/run.sh` runs them with Cyclone DDS and Fast DDS (#56).
- Interoperation with OpenRTM-aist 2.0's data ports over its Fast DDS
  transport: the example `openrtm` in Rust, C++ and Python behaves as an
  OutPort or InPort of `RTC::TimedLong`, and `interop/openrtm.sh` (CI job
  `openrtm`, OpenRTM-aist 2.0.2 on Ubuntu 22.04) runs it with OpenRTM's
  ConsoleIn and ConsoleOut in both directions (docs/openrtm.md, #48).
- The crate `rustorb-dds-corba`: CORBA TypeCodes as DDS-XTypes types
  (and so TypeObjects) and back, and anys as DynamicData and back, on
  `rustorb-core` 0.3. Extensibility and keys, which TypeCodes do not
  have, come from options; member IDs are sequential. The TypeObjects are
  those rustorb-idl describes for the same IDL (docs/corba.md, #47).
- The Java binding (`java/`, Java 22 or newer): the DDS Java 5 PSM
  (`org.omg.dds`, a subset) on the C ABI through the FFM API, with no
  JNI: DomainParticipant, Topic, Publisher, Subscriber, DataWriter,
  DataReader with their QoS, statuses and listeners, samples, conditions
  and WaitSets, and the exceptions of the PSM; a Maven project with JUnit
  tests and the examples `HelloWorldExample` and `KeyedExample`.
  rustorb-idl writes the types and a `<Name>Codec` per type
  (`-bjava -Wbdds_only`, or `-Wbdds` beside the CORBA code).
  `interop/run.sh` runs them with Cyclone DDS and Fast DDS (#46).
- The C++ binding (`cpp/`, header only, C++17): the ISO/IEC C++ PSM for
  DDS (`<dds/dds.hpp>`) on the C ABI: DomainParticipant, Topic,
  Publisher, Subscriber, DataWriter, DataReader with their QoS, statuses
  and listeners, samples, conditions and WaitSets, and the exceptions of
  the PSM; a CMake project with tests, the examples `hello_world` and
  `keyed`, and a CMake package (`find_package(rustorb_dds)`). rustorb-idl
  writes the types (`-bc++11 -Wbdds_only`, or `-Wbdds` beside the CORBA
  code). `interop/run.sh` runs them with Cyclone DDS and Fast DDS (#45).
- The C ABI `rustorb-dds-ffi` (`include/rustorb/dds.h`, `rdds_` prefix),
  which the C++ and Java bindings are built on: types built member by
  member as DDS-XTypes `DynamicTypeBuilder` does, samples written and read
  as streams of values in the order of their type (the library encodes
  them), the DCPS entities with their QoS, statuses and listeners,
  conditions and WaitSets (#44).

### Changed

- The minimum supported Rust version is 1.89, for `File::try_lock` (#71).
- rustorb-cdr and rustorb-typesupport 0.6.0 (from 0.2.0), and
  rustorb-core 0.6.0 for rustorb-dds-corba (#65). rustorb-cdr writes the
  XCDR2 encapsulation identifiers of DDS-XTypes Table 60 (`CDR2_LE` is
  `0x0007`) itself since 0.5.0, so rustorb-dds no longer rewrites them;
  it still reads those of Table 39.
- One version for every package, set with `tools/set-version.py`, and
  one tag `v<version>` that publishes the crates and the Python package
  (`.github/workflows/release.yml`, #75).

### Fixed

- Tests use domain ids of 100 or less, so that their ports stay below the
  ephemeral port range and do not fail with `AddrInUse` (#64).
- Readers take samples whose encapsulation counts padding octets that
  the payload does not have (OpenDDS 3.31 leaves them out of a DATA that
  ends a message); they were dropped (#68).
- A dispose or an unregister carries the key payload as well as the key
  hash when an OpenDDS reader is matched, as OpenDDS 3.31 needs it (#68).

## [python-0.1.0] - 2026-11-05

### Added

- The Python package `rustorb-dds` (`import rustorb_dds`), with its native
  module in the `rustorb-dds-python` crate (PyO3, maturin): types declared
  as Python classes or as DynamicTypes, DomainParticipant, Topic,
  Publisher, Subscriber, DataWriter, DataReader, QoS, WaitSet, conditions
  and listeners (#35). rustorb-idl writes the type declarations from IDL
  (`-bpython -Wbdds_only`).
