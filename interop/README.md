# Interoperability tests

`run.sh` runs a hello world between rustorb-dds and other DDS
implementations on one host, in both directions, and checks that the
subscriber receives the samples (rustorb-dds#8), best-effort and reliable
(rustorb-dds#16), keyed instances with dispose and unregister
(rustorb-dds#17), samples too large for a datagram, sent as DATA_FRAG
(rustorb-dds#18), TRANSIENT_LOCAL late joiners and LIVELINESS
(rustorb-dds#19), and LIFESPAN (rustorb-dds#155).

| Peer | Where it comes from | Program |
|---|---|---|
| Cyclone DDS | Ubuntu 24.04 packages `cyclonedds-dev`, `cyclonedds-tools` | `cyclonedds/hello.c`, type code from `idlc` |
| Fast DDS | Ubuntu 24.04 packages `libfastrtps-dev`, `fastddsgen` | `fastdds/hello.cpp`, type code from `fastddsgen` |
| OpenDDS 3.31 | the image `ghcr.io/opendds/opendds:DDS-3.31` (`OPENDDS_IMAGE`) | `opendds/hello.cpp`, `keyed.cpp`, `evolve.cpp`, `tree.cpp`, type code from `opendds_idl` |

The peers are black boxes: the programs use their public APIs and the
code their generators make from `idl/HelloWorld.idl` and `idl/Keyed.idl`.
Their source code is not read (see [CONTRIBUTING.md](../CONTRIBUTING.md)).
The rustorb-dds side is the `hello_world` and `keyed` examples of the
`rustorb-dds` crate (`cyclonedds/keyed.c` and `fastdds/keyed.cpp` on the
peers' side).

## Running

```sh
sudo apt-get install cmake g++ tcpdump \
  cyclonedds-dev cyclonedds-tools libfastrtps-dev fastddsgen
interop/run.sh              # every peer
interop/run.sh fastdds      # one peer
interop/run.sh opendds      # OpenDDS, in Docker
```

OpenDDS has no Ubuntu package: `run.sh opendds` builds its programs in
a container of `OPENDDS_IMAGE` (with cmake and g++ added) and runs each
one in a container on the host's network (`--network host`), with
`opendds/rtps.ini` (RTPS discovery and the RTPS_UDP transport).
`OPENDDS_IMAGE=` (empty) builds and runs them with an OpenDDS installed
on the host (`DDS_ROOT`) instead. `opendds/rtps.ini` asks for socket
buffers of 4 MiB, which `net.core.rmem_max` and `net.core.wmem_max` must
allow (`sudo sysctl -w net.core.rmem_max=4194304
net.core.wmem_max=4194304`); with less, the `-large` cases lose most
fragments on the OpenDDS side and time out. The OpenDDS programs have
no security, content filter or liveliness cases, so those are skipped
for it.

Each case is a publisher and a subscriber in their own processes on a
domain of its own. The publisher waits until it sees the subscriber, waits
half a second more, then writes `SEND` samples (default 20) every
`INTERVAL` ms (default 100). The case passes when the subscriber gets
`COUNT` samples (default 3) with the right content within `TIMEOUT`
seconds (default 30). In these cases everything is best-effort, so the
first few samples may be lost while the subscriber is still matching the
writer.

The `-reliable` cases make both sides RELIABLE with KEEP_ALL history. The
publisher sends `RELIABLE` samples (default 50) every 20 ms and waits until
they are acknowledged; the subscriber must get all of them, 1, 2, 3... in
order. On the rustorb-dds side, one in `DROP` (default 5) user datagrams
received is dropped at random, so that lost DATA, HEARTBEAT and ACKNACK
must be repaired: when rustorb-dds subscribes, the peer's writer repairs;
when it publishes, its own writer does. `DROP=0` turns this off.

The `-transient-local` cases are like the reliable ones, with both
sides TRANSIENT_LOCAL, but the publisher writes its `RELIABLE` samples at
once, before there is a subscriber, then waits for one and for its
acknowledgments. The subscriber creates its reader two seconds late and
must still get all of them, in order.

The `-lifespan` cases (rustorb-dds#155) are TRANSIENT_LOCAL ones whose
writer has a LIFESPAN of 1 s, with three batches of 10 samples. The
publisher writes the first at once, before the subscriber's reader
exists: they expire in the writer's history before it comes. Once
matched, it writes the second and waits for its acknowledgment; the
subscriber does not take anything for 3 s, so they expire in its reader.
Four seconds later the publisher writes the third. The subscriber must
get the third batch, in order, and none of the others. Two things of
Fast DDS 2.11, seen between two Fast DDS programs too: its writer stops
sending to a reader once samples that reader has not acknowledged yet
expire, so the Fast DDS publisher sends HEARTBEATs every 200 ms (instead
of 3 s) to have the second batch acknowledged first; and its reader
gives out samples that expired in it, so the Fast DDS subscriber lets
the second batch through and checks only the first and the third.
OpenDDS has no lifespan case.

The `-transient` and `-persistent` cases (rustorb-dds#71) go from
rustorb-dds only. Its publisher writes `RELIABLE` samples with a
TRANSIENT writer and deletes the writer at once; its participant keeps
them (DURABILITY_SERVICE KEEP_ALL). For `-persistent`, a PERSISTENT
writer of a first participant writes them, that participant is
deleted, and the PERSISTENT writer of a second one takes them up from
its file. The subscriber creates a TRANSIENT reader (TRANSIENT_LOCAL for
Fast DDS, see below) two seconds late and must get them all, in order.

The `-filtered` cases (rustorb-dds#56) are like the reliable ones, but
the subscriber reads a content filtered topic, `index > %0 AND message
LIKE 'Hello%'` with half the count for `%0`, and must get exactly the
samples after the first half, in order. The rustorb-dds reader announces
its filter (`PID_CONTENT_FILTER_PROPERTY`) and filters what comes. Cyclone
DDS 0.10.4 has no SQL filters, so only its writer takes part. Fast DDS
2.11.2 makes a ContentFilteredTopic only of a type whose TypeObject it
has, so its side is `hello_filtered`, built with the code of `fastddsgen
-typeobject` (the other programs are built without it). Observed: the
Fast DDS writer, with the TypeObject, still sends every sample to the
rustorb-dds reader rather than filtering on its side; the Fast DDS reader
announces its filter in the layout of DDSI-RTPS 2.5, 9.6.3.1 (a capture
is in the `fast_dds_content_filter` test of `rustorb-rtps`).

The `-v<N>-to-<peer>-v<M>-<kind>` cases (Cyclone DDS and OpenDDS: Fast
DDS 2.11.2 has no TypeLookup service) use the `evolve` programs (the `evolve`
example on the rustorb-dds side): the publisher has version N of the type
and the subscriber version M, from `idl/EvolveV1.idl` and
`idl/EvolveV2.idl`, where version 2 has one more member. `kind` is
`appendable` or `mutable`. Both sides write and take XCDR2, RELIABLE and
KEEP_ALL; the publisher writes `COUNT` samples and the subscriber checks
the members both versions have. The rustorb-dds side must have got the
peer's TypeObject with TypeLookup (`RUSTORB_EXPECT_TYPE_LOOKUP`), and the
peer gets rustorb-dds's from it.

The `-v<N>-to-rustorb-dynamic-<kind>` and `rustorb-dynamic-to-<peer>-v<N>-<kind>`
cases (Cyclone DDS and OpenDDS, for the same reason) use the `dynamic` example
on the rustorb-dds side, which is not built with the type: it gets the
type of the peer's writer or reader with TypeLookup (its COMPLETE
TypeObjects) and reads or writes DynamicData of it, with the members of
the evolve programs looked up by name.

The `-tree` cases (OpenDDS only, rustorb-dds#70) send a recursive type,
`Tree::Node` of `idl/Tree.idl` (a node with a sequence of nodes), with
the `tree` example on the rustorb-dds side and `opendds/tree.cpp`. Its
TypeObjects are identified by their strongly connected component (SCC
identifiers, DDS-XTypes 1.3, 7.3.4.9.2), so the two sides match only if
they make the same component hash. Cyclone DDS 0.10.4's `idlc` does not
finish on a recursive type, and Fast DDS 2.11.2 has no TypeObjects, so
they have no `-tree` cases.

The `python-` cases (rustorb-dds#35) run the Python binding's examples
in `python/examples` on the rustorb-dds side, with the same command
lines as the Rust examples: `hello_world.py` (best effort and reliable),
`keyed.py`, and, with Cyclone DDS and OpenDDS, `dynamic.py` (mutable), which takes
the type from the peer like the `dynamic` example. They need the
`rustorb_dds` package installed in `PYTHON` (default `python3`): `pip
install ./python`. Without it they are skipped.

The `-liveliness-<kind>` cases use the `liveliness` programs (the
`liveliness` example on the rustorb-dds side) with the LIVELINESS kind
`automatic`, `participant` (MANUAL_BY_PARTICIPANT) or `topic`
(MANUAL_BY_TOPIC) and a lease of `LEASE` ms (default 1000) on both
sides. The publisher writes sample 1, asserts its liveliness every
quarter lease for three leases (on the participant or on the writer;
nothing for automatic), writes sample 2, keeps silent for four leases
and writes sample 3. The subscriber checks its reader's
LIVELINESS_CHANGED status: the writer stays alive up to sample 2; after
it a manual writer becomes not alive and an automatic one stays alive;
after sample 3 the writer is alive. `ONLY=liveliness` runs only these.

The `-large` cases send hello world samples whose message is
`LARGE_SIZE` octets (default 300000), more than a UDP datagram holds, so
both sides send them as DATA_FRAG. Each message is letters that depend on
the index, and the subscriber checks it. `-large-best-effort` is like the
best-effort case (`COUNT` of `SEND` samples must arrive whole);
`-large` is like the reliable case (`LARGE` samples, default 10, every
one in order, with `DROP` losses on the rustorb-dds side, so lost
fragments are asked for again with NACK_FRAG).

The `-keyed` cases use `Keyed::Shape`, whose key is `id`, RELIABLE and
KEEP_ALL. The publisher writes `KEYED` samples (default 30) to the
instances id 1, 2, 3 in turn, then disposes id 2 and unregisters id 3
(without autodispose). The subscriber must get every sample, each
instance's in order, then see id 2 NOT_ALIVE_DISPOSED and id 3
NOT_ALIVE_NO_WRITERS.

The `-secure` cases (rustorb-dds#59) are the best-effort hello world with
DDS Security on both sides: authentication (PKI-DH), access control and
the AES-GCM-GMAC cryptography of DDS Security 1.2. `security/gen.sh`
makes, with openssl, an identity CA and an EC P-256 certificate for each
side, and a permissions CA that signs the governance (every topic with
discovery, liveliness, metadata and data encrypted) and the permissions
(both subjects may publish and subscribe everything); and each side's
configuration: `RUSTORB_DDS_SECURITY` for the `hello_world` example,
`CYCLONEDDS_URI` for Cyclone DDS, `FASTRTPS_DEFAULT_PROFILES_FILE` for
Fast DDS. The `-secure-rtps-reliable` cases are the reliable ones with
the same and whole RTPS messages encrypted too (`rtps_protection_kind`
ENCRYPT). The `-secure-large` cases send `LARGE_SIZE` samples (as
DATA_FRAG) reliably with the data encrypted and losses on the rustorb
side, the `-secure-sign-large` ones with the data signed
(`security-SIGN`, rustorb-dds#140). The Python and C++ `hello_world` examples take the same
`RUSTORB_DDS_SECURITY` file and pass it as the PROPERTY of the
participant QoS (rustorb-dds#69): `-to-python-secure`,
`python-to-*-secure` and `*-cpp-secure-rtps-reliable`. rustorb's private
key is encrypted (PKCS #8, `dds.sec.auth.password`), and rustorb-dds is
given a CRL of the identity CA (`rustorb.dds.sec.auth.crl`) that revokes
a third certificate, so it checks the peer's against it (rustorb-dds#73).
`SECURITY=0` skips them.

Results go to `target/interop` (or `$OUT`):

- `versions.txt`: the versions of rustc and of the peers' packages
- `results.txt`: PASS or FAIL for each case
- `<case>/pub.log`, `<case>/sub.log`: the output of both sides
- `<case>/capture.pcap`: the UDP traffic, kept only when the case fails.
  It is taken with tcpdump when it runs as root or with sudo (`CAPTURE=0`
  turns it off). Wireshark decodes RTPS.

The CI job `interop` runs the script on Ubuntu 24.04 and keeps the results
as an artifact; the job `opendds` runs `run.sh opendds`. With `DUMP=1`
(set in CI), the script prints an RTPS trace of each failed case's
capture (`rtps_dump.py --trace`: user DATA, DATA_FRAG and their
acknowledgments, SEDP and TypeLookup).

## Results

| Date | rustorb-dds | Cyclone DDS | Fast DDS | Result |
|---|---|---|---|---|
| 2026-11-03 | rustorb-dds#8 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 4 cases pass |
| 2026-11-03 | rustorb-dds#16 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 8 cases pass (DROP 5, four runs; DROP 2 once) |
| 2026-11-03 | rustorb-dds#17 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 12 cases pass |
| 2026-11-03 | rustorb-dds#18 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 20 cases pass |
| 2026-11-03 | rustorb-dds#19 (part 1) | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 24 cases pass |
| 2026-11-03 | rustorb-dds#19 (part 2) | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 36 cases pass |
| 2026-11-03 | rustorb-dds#20 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 36 cases pass |
| 2026-11-03 | rustorb-dds#32 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 42 cases pass |
| 2026-11-04 | rustorb-dds#33 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 50 cases pass |
| 2026-11-04 | rustorb-dds#34 | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 58 cases pass |
| 2026-11-04 | rustorb-dds#35 (Python binding) | 0.10.4 | 2.11.2 (Fast CDR 1.1.0, fastddsgen 2.3.0) | all 74 cases pass (16 Python) |
| 2026-11-12 | rustorb-dds#59 (DDS Security) | 0.10.4 | 2.11.2 | the 8 `-secure` cases pass (also with RTPS protection SIGN, by hand) |
| 2026-11-14 | rustorb-dds#69 (security from Python and C++, secure SPDP) | 0.10.4 | 2.11.2 | the 16 `-secure` cases pass (8 from Python and C++) |

| Date | rustorb-dds | OpenDDS | Result |
|---|---|---|---|
| 2026-11-14 | rustorb-dds#68 | 3.31 (`ghcr.io/opendds/opendds:DDS-3.31`) | all 54 cases pass (Rust, Python, C++, Java) |

Found on the way:

- Recursive types (rustorb-dds#70): the anonymous `sequence<Node>` is a
  type of the strongly connected component as well (XTypes 7.3.4.9.1
  draws it as a vertex); with it, `Tree::Node` gets the MINIMAL and
  COMPLETE hashes OpenDDS 3.31 gives it, and the `-tree` cases pass.
  OpenDDS does not take a getTypes request whose type is an SCCIdentifier
  (`Sedp::TypeLookupRequestReader::data_received_i: failed to take type
  lookup request`), which 7.6.3.3.4.2 says a request for such a type
  uses, so the `tree` example with `discover` does not learn the type
  from OpenDDS (it does from rustorb-dds, `tests/xtypes.rs`).

- Bitsets (rustorb-dds#70): DDS-XTypes 1.3 gives a bitset TypeObjects but
  no serialization. rustorb-dds writes one as the smallest unsigned
  integer that holds its bits. Fast DDS 2.11.2 (fastddsgen 2.3.0) writes
  each field as its own holder type (`char`, `bool`, `int8_t`...), so a
  bitset does not go between them. Cyclone DDS 0.10.4's `idlc` does not
  parse bitsets. There are no bitset cases.

- OpenDDS 3.31 (rustorb-dds#68): `opendds_idl` makes a struct a topic
  type only with `@topic` or `--no-default-nested`, its default
  extensibility is APPENDABLE (the other peers make the hello world
  FINAL, so `--default-extensibility final`), and it puts COMPLETE
  TypeObjects in the type information only with `-Gxtypes-complete`
  (without, the dynamic cases never got a type). The programs must be
  built with the C++ standard of the OpenDDS libraries (another one made
  them crash). Its writers sent DATA to the user multicast locator
  (rustorb-dds no longer announces one by default, #125), with
  the `octetsToNextHeader` of the last submessage 0, and count in the
  encapsulation options 1 to 3 octets of padding that the payload does
  not have; rustorb-dds dropped those samples (the string at the end came
  out short) until it ignored a padding count larger than what is there.
  It registers an instance with a DATA of status 0 and a key payload
  (K flag), and its readers need the key payload with a dispose or an
  unregister, which rustorb-dds now adds when a reader of OpenDDS
  (vendor id `0x0103`) is matched; Fast DDS still gets the key hash
  alone (see Keyed below). For the `-large` cases its default socket
  buffer lost most of the 12 KiB datagrams of fragments; it asks for
  them with NACK_FRAG after each HEARTBEAT. Its reader handles each
  HEARTBEAT in time proportional to the HEARTBEAT's first sequence
  number (`RtpsUdpReceiveStrategy::remove_fragments` visits every number
  below it, about 0.15 µs each): with a writer that keeps only what is
  not acknowledged, the cost grows with the number of samples written,
  to milliseconds after some ten thousand (rustorb-dds#124). The
  HEARTBEATs of rustorb-dds to an OpenDDS reader keep their first
  sequence number at the start of the reader's range
  (`ReliableWriter::steady_heartbeat_first`); a change no longer kept
  that it asks for is answered with a GAP. A reader deleted before its
  participant used to leave OpenDDS's `wait_for_acknowledgments` waiting;
  it now acknowledges what came first, as a deleted participant does.

- DDS Security (rustorb-dds#59): Cyclone DDS 0.10.4 starts no handshake
  with a participant that does not announce the secure SPDP endpoints
  (`BUILTIN_PARTICIPANT_SECURE_WRITER`/`READER`), and sends its handshake
  messages as DATA_FRAG (with fragments of 1344 octets). Fast DDS 2.11
  compares `c.dsign_algo` and `c.kagree_algo` octet by octet, so they go
  without a NUL; it compares the subject names and algorithms of the
  identity and permissions tokens with its own, written
  `/C=JP/O=rustorb/CN=...` and `ECDSA-SHA256`; and it takes the
  participant crypto tokens only when there is exactly one, so one of
  kind NONE goes when RTPS messages are not protected. With an RSA
  certificate signed by an EC CA, Fast DDS announced `ECDSA-SHA256` as
  its `c.dsign_algo` and the handshake failed, so the cases use EC keys
  only.
- DDS Security with DATA_FRAG (rustorb-dds#140): Cyclone DDS 0.10.4
  and Fast DDS 2.11.2 protect the payload of each DATA_FRAG on its own:
  each starts with a CryptoHeader and ends with a CryptoFooter, while
  sampleSize and the fragment numbers are those of the unprotected
  sample. rustorb-dds protected the whole sample, then split it, so
  protected samples of 64 KiB or more were lost both ways; it now does
  as they do with every other vendor, and keeps the whole sample with
  rustorb-dds.

- Large samples, best effort: Fast DDS 2.11 leaves its UDP receive
  buffer at the system's default (208 KiB on Linux), smaller than one
  300,000-octet sample that rustorb-dds sends at once as DATA_FRAGs, so
  `rustorb-to-fastdds-large-best-effort` lost nearly every sample on a
  machine that drains the socket slowly. With large samples the Fast DDS
  `hello` asks for 4 MiB (`listen_socket_buffer_size`, as rustorb-dds
  does), and CI allows it (`net.core.rmem_max`).

- Fast DDS 2.11 sends its first ACKNACK with `readerSNState.base = 0`
  and no bits, which 8.3.5.5 calls invalid. rustorb-rtps used to drop
  the message, so the SEDP data was only repaired at the next periodic
  HEARTBEAT and the first second of samples was lost. ACKNACK now takes
  an empty set with base 0 as base 1.
- Both peers accept `VENDORID_UNKNOWN` in the RTPS header and the
  `PID_KEY_HASH` that rustorb-dds sends in-line in SEDP.
- Reliable (rustorb-dds#16): Cyclone DDS 0.10.4 puts a HEARTBEAT after
  each DATA and answers an ACKNACK at once. Fast DDS 2.11.2 sends DATA
  without a HEARTBEAT and a periodic HEARTBEAT about every 3 s, so a loss
  lost DATA is repaired only after that; with heavy losses (`DROP=3`) a
  run can take long enough for its `wait_for_acknowledgments` to time
  out. Both accept DATA and HEARTBEAT addressed to their reader's
  entity id, and the INFO_TS that rustorb-dds sends before each DATA.
- A drop pattern that repeats (every n-th datagram) lines up with how the
  peers send (Cyclone DDS sends new data and a repair in two datagrams in
  a row) and loses the same kind each time, so the drops are random.
- Keyed (rustorb-dds#17): neither peer puts `PID_KEY_HASH` in a DATA
  with a value, so rustorb-dds finds the instance from the value's key
  members. For a dispose or an unregister, Cyclone DDS 0.10.4 sends a
  DATA with the K flag, `PID_STATUS_INFO` and a key payload (the key
  holder in XCDR1, `CDR_LE`) and no key hash; rustorb-dds matches the key
  payload against the instances it knows. Fast DDS 2.11.2 sends
  `PID_KEY_HASH` and `PID_STATUS_INFO` in-line with no payload. Fast DDS
  takes the wrong instance for a dispose that carries a key payload, even
  with the key hash in-line, so rustorb-dds sends the key hash and the
  status alone, which both peers accept.
- DATA_FRAG (rustorb-dds#18), seen in captures of the `-large` cases:
  Cyclone DDS 0.10.4 sends fragments of 1344 octets, ten in each
  DATA_FRAG, each followed by a HEARTBEAT_FRAG; rustorb-dds answers a
  HEARTBEAT_FRAG with a NACK_FRAG for the fragments it misses. Fast DDS
  2.11.2 sends fragments of 65324 octets, one per DATA_FRAG, followed by
  a HEARTBEAT, and no HEARTBEAT_FRAG. Both pad the last DATA_FRAG of a
  sample to a multiple of four octets, which is not part of the sample;
  rustorb-dds drops octets past `sampleSize`. Both take rustorb-dds's
  4096-octet fragments, three in a DATA_FRAG, and neither sends in-line
  QoS with fragments of an unkeyed type. Fast DDS asked with NACK_FRAG
  for fragments its socket dropped, and rustorb-dds resent only those.
- rustorb-dds asks for a 4 MiB receive buffer on its sockets: with the
  Linux default (208 KiB), a burst of fragments of one 200 KB sample
  overflowed it and best-effort samples were lost. It also asks for a
  1 MiB send buffer: on macOS the send buffer bounds the largest
  datagram, 9216 octets by default, and larger sends failed with
  `EMSGSIZE`.
- TRANSIENT_LOCAL (rustorb-dds#19): a Cyclone DDS 0.10.4 writer with
  KEEP_ALL history and TRANSIENT_LOCAL durability sent a late reader only
  its last sample (50 of 50), until its DURABILITY_SERVICE history was set
  to KEEP_ALL too: that policy, KEEP_LAST 1 by default, bounds what it
  keeps for late joiners. `cyclonedds/hello.c` sets it. Fast DDS 2.11.2
  sends the writer's whole history.
- TRANSIENT (rustorb-dds#71): Fast DDS 2.11.2 does not create a
  TRANSIENT reader without its persistence plugin configured ("Cannot
  create persistence service. Persistence GUID not specified"), so its
  reader in the `-transient` and `-persistent` cases is TRANSIENT_LOCAL.
  Cyclone DDS 0.10.4 takes the TRANSIENT reader, and the
  `PID_DURABILITY_SERVICE` that rustorb-dds announces.
- `dds_wait_for_acks` of Cyclone DDS 0.10.4 does not wait for a reader
  that has not yet answered a HEARTBEAT; the ACKNACK that rustorb-dds
  sends when it matches a writer (before any HEARTBEAT) does not count.
  The transient-local publisher called it right after the reader matched
  and, about one run in three, it returned before any sample was sent and
  the publisher exited (rustorb-dds#20). `cyclonedds/hello.c` now waits
  half a second first, as the other cases do.
- LIVELINESS (rustorb-dds#19): Fast DDS 2.11.2 marks the payload of its
  participant messages (`ParticipantMessageData`, 9.6.3.1) `PL_CDR_LE`,
  though what follows is plain CDR; Cyclone DDS 0.10.4 marks it `CDR_LE`.
  rustorb-dds reads both and sends `CDR`. Fast DDS writes an automatic
  liveliness message every `announcement_period` (a Fast DDS setting,
  set to a third of the lease here). The locators it announces include
  some that are not UDPv4; a MANUAL_BY_TOPIC liveliness HEARTBEAT that
  cannot be sent to those is skipped, as a write's DATA is.
- XTypes in discovery (rustorb-dds#32): Cyclone DDS 0.10.4 announces
  `PID_TYPE_INFORMATION` (XCDR2, no encapsulation header, in the byte
  order of the parameter list) and `PID_DATA_REPRESENTATION` `[XCDR,
  XCDR2]` for its writers and readers, and no
  `PID_TYPE_CONSISTENCY_ENFORCEMENT` (its default). Its TypeIdentifiers
  for `HelloWorld::Greeting` and `Keyed::Shape` are those rustorb-dds
  computes, so they match by TypeInformation. Fast DDS 2.11.2 announces no
  TypeInformation and no DATA_REPRESENTATION; its readers announce
  `PID_TYPE_CONSISTENCY_ENFORCEMENT` with the default values. rustorb-dds
  takes a reader that announces its TypeInformation but no policy to have
  the default policy (DDS-XTypes 7.6.3.4.1 says to assume
  DISALLOW_TYPE_COERCION, meant for implementations without XTypes).
- XCDR2 samples (rustorb-dds#32): Cyclone DDS 0.10.4 drops, as a
  malformed message, a DATA whose encapsulation identifier is `0x0011`
  (PLAIN_CDR2 little endian in DDS-XTypes Table 39 and DDSI-RTPS 2.5
  Table 10.3), and writes `0x0007` (`CDR2_LE`, Table 60) itself.
  rustorb-cdr 0.5 and later write the Table 60 values (0.2 wrote those
  of Table 39, which rustorb-dds rewrote until #65); rustorb-dds reads
  both.
- TypeLookup (rustorb-dds#33): Cyclone DDS 0.10.4 announces the four
  TypeLookup endpoints (bits 12 to 15 of `availableBuiltinEndpoints`);
  Fast DDS 2.11.2 does not, and has no TypeLookup service. Cyclone asks
  for the TypeObject of a remote type whose TypeIdentifier it does not
  know with getTypes, sent to all the request readers it matched, with the
  `instanceName` `dds.builtin.TOS.<GUID of the participant asked>` (the
  32 hexadecimal digits of the whole GUID). The payload is XCDR2 with the
  encapsulation identifier `0x0007` (Table 60); the request and reply
  structs and their headers have no DHEADER and the unions have one; the
  sequences in the MUTABLE `_In` and `_Out` structs have an EMHEADER with
  length code 5. It writes the writer GUID of a SampleIdentity as four
  32-bit integers, so its octets come byte-swapped in a little-endian
  payload, and in a reply it does not put the identity of the request it
  answers, so rustorb-dds takes a reply that matches none of its requests
  for its oldest request of the same operation to the participant that
  answers. It answers rustorb-dds's requests, and takes rustorb-dds's
  replies.

## ROS 2

`ros2.sh` runs ROS 2's demo talker and listener (`demo_nodes_cpp`, topic
`/chatter` of type `std_msgs/msg/String`) against the `ros2` example of
the `rustorb-dds` crate, and its `add_two_ints_client` and
`add_two_ints_server` (service `/add_two_ints` of type
`example_interfaces/srv/AddTwoInts`) against the `ros2_service` example,
in both directions, with each ROS 2 middleware: `rmw_fastrtps_cpp` (Fast
DDS) and `rmw_cyclonedds_cpp` (Cyclone DDS) (rustorb-dds#21, #57). ROS 2
is a black box: its programs as distributed. What ROS 2 services put on
DDS, as seen in captures, is in [docs/rpc.md](../docs/rpc.md).

```sh
source /opt/ros/jazzy/setup.bash
interop/ros2.sh
RMWS=rmw_fastrtps_cpp interop/ros2.sh    # one middleware
```

ROS 2 Jazzy comes from the ROS 2 packages for Ubuntu 24.04
(`ros-jazzy-demo-nodes-cpp`, `ros-jazzy-rmw-fastrtps-cpp`,
`ros-jazzy-rmw-cyclonedds-cpp` from packages.ros.org), or from the
`osrf/ros:jazzy-desktop` container image, which has rmw_fastrtps_cpp only.
In a container, run with `--network host` and give the example built on
the host in `RUST`. A rustorb-dds listener must hear `COUNT` messages
(default 5) from the ROS 2 talker; the ROS 2 listener must hear all
`COUNT` messages of the rustorb-dds talker, in order. The CI job `ros2`
runs the script and keeps the logs as an artifact.

The script then tries the ROS 2 layer, `rustorb-dds-ros2`
([docs/ros2.md](../docs/ros2.md)):

- `typehashes`: the example `ros2_typehash` computes the RIHS01 hash of
  every `.msg` and `.srv` under `AMENT_PREFIX_PATH`, and of the
  definitions built into the crate; `ros2_typehash.py` compares them with
  the hashes ROS 2 installs in the `.json` file next to each interface.
- `rustorb-node-to-<rmw>`: the example `ros2_node talker` (node
  `/rustorb_talker`, `/chatter` and `/cmd_vel` of type
  `geometry_msgs/msg/Twist`, types read from the `.msg` files): `ros2 node
  list` must show the node, `ros2 topic info -v /chatter` its node name
  and the type hash, and `ros2 topic echo --once /cmd_vel` a message.
- `<rmw>-to-rustorb-node`: the demo talker and `ros2 topic pub /cmd_vel`
  against `ros2_node listener` and `ros2_node twist_listener`, which
  must hear the messages and find the type hash in the writers'
  USER_DATA.

The node cases need the ROS 2 command line (`ros-jazzy-ros2node`,
`ros-jazzy-ros2topic`) and `ros-jazzy-geometry-msgs`, which the CI job
installs; without the command line, they are skipped.

With `TYPELOOKUP_RMWS` (rustorb-dds#159), the TypeLookup cases
`<rmw>-typelookup-to-rustorb` and `rustorb-typelookup-to-<rmw>`: the
example `ros2_typelookup` makes a reader or a writer of a type that is
ROS 2's `std_msgs/msg/String` with `string<256> data`, whose
TypeIdentifiers differ from ROS 2's, against the demo talker or
listener; it must match it once the TypeObjects of ROS 2's type have come
by TypeLookup. They are for ROS 2 Lyrical and later (Fast DDS 3.x); the
CI job `ros2-lyrical` runs the script with them in the image
`ros:lyrical-ros-base`. What Fast DDS 3.6 (rmw_fastrtps_cpp 9.4.10)
does, seen from outside:

- Lyrical's demo talker and listener use `example_interfaces/msg/String`
  (`example_interfaces::msg::dds_::String_`), not `std_msgs/msg/String`.
  ros2.sh then has the examples use that type (`ROS2_STRING_TYPE`), for
  the cases that run them against the demo nodes. The TypeLookup cases
  keep the name `std_msgs::msg::dds_::String_`: with TypeObjects, the
  names of the types do not need to be the same.
- Its endpoints carry a TypeInformation; the types are FINAL. A
  rustorb-dds type of the same shape has the same TypeIdentifiers, and
  the endpoints match with no TypeLookup.
- For a type it does not know, it sends getTypeDependencies, then getTypes,
  for the COMPLETE identifier, with an `instanceName` built from the GUID
  prefix of the participant asked and the entity of one of its SEDP
  writers (`000003c2`, `000004c2`) or `000301c3`, never `000001c1`.
  rustorb-dds answers any `instanceName` of its prefix.
- It answers a getTypes for a MINIMAL identifier with the COMPLETE
  TypeObject (under its COMPLETE identifier). rustorb-dds then builds the
  MINIMAL TypeObjects from the COMPLETE ones, keeps them when they hash
  to the identifiers announced, and asks for the COMPLETE TypeObjects of
  the types the type depends on.
- Once it has the TypeObjects, it still does not match a type that is
  not the same (`string<256>` against `string`, either way): only
  rustorb-dds's side matches, and no data flows. The cases check that.

What a ROS 2 (Jazzy) node puts on DDS, seen from outside (with
`ros2 topic info -v` and in captures):

- A topic `/name` is the DDS topic `rt/name` (services use `rq/` and
  `rr/`). A message type `pkg/msg/Name` is the DDS type
  `pkg::msg::dds_::Name_`; `idl/String.idl` declares `std_msgs/msg/String`
  in that form, and the example's type is what `rustorb-idl -brust
  -Wbdds_only` generates from it. The type is not keyed.
- The demo talker and listener use the default profile: RELIABLE,
  VOLATILE, KEEP_LAST(10). History depth is not sent over DDS:
  `ros2 topic info -v` shows `UNKNOWN` for it.
- Each participant announces `enclave=/;` in its USER_DATA. Each writer
  and reader announces `typehash=RIHS01_<sha256>;` in its USER_DATA, the
  hash of its type's description (`RIHS01_df668c74...6b1a18` for
  `std_msgs/msg/String`). Matching does not need either: without them,
  ROS 2 shows the endpoint's type hash as `INVALID` and its node as
  `_CREATED_BY_BARE_DDS_APP_`; with them, the hash, and the node as
  `_NODE_NAME_UNKNOWN_`. The node name and namespace come from the topic
  `ros_discovery_info` (type `rmw_dds_common::msg::dds_::ParticipantEntitiesInfo_`),
  which the example does not write; the crate `rustorb-dds-ros2` does
  ([docs/ros2.md](../docs/ros2.md)).
- The demo talker starts publishing at once, so a listener that matches
  it late misses the first messages; the example's talker waits for a
  listener first.

| Date | rustorb-dds | ROS 2 | Result |
|---|---|---|---|
| 2026-11-03 | rustorb-dds#21 | Jazzy, rmw_fastrtps_cpp 8.4.4 (Fast DDS 2.14.6), `osrf/ros:jazzy-desktop` | both cases pass |
| 2026-11-03 | rustorb-dds#21 | Jazzy, rmw_fastrtps_cpp 8.4.4 (Fast DDS 2.14.7) and rmw_cyclonedds_cpp 2.2.4 (Cyclone DDS 0.10.5), CI job `ros2` | all 4 cases pass |
| 2026-11-10 | rustorb-dds#57 | Jazzy, rmw_fastrtps_cpp, `osrf/ros:jazzy-desktop` | all 4 cases pass, the 2 service cases included |
| 2026-12-21 | rustorb-dds#159 | Lyrical, rmw_fastrtps_cpp 9.4.10 (Fast DDS 3.6.2), `osrf/ros:lyrical-desktop` | all 9 cases pass, the 2 TypeLookup cases included (the reader's did not before #159) |

## OpenRTM-aist 2.0

`openrtm.sh` runs OpenRTM-aist 2.0's example components ConsoleIn (an
OutPort `out` of `RTC::TimedLong`) and ConsoleOut (an InPort `in`),
connected with OpenRTM-aist's Fast DDS transport (`FastRTPSTransport.so`,
`interface_type=fast-rtps`), against the `openrtm` examples of rustorb-dds
in Rust, C++ and Python, in both directions (rustorb-dds#48). OpenRTM-aist
is a black box: its programs as distributed, configured by `rtc.conf`; no
name server is needed. OpenRTM-aist 2.0.2's ports join domain 0 and the
topic `chatter` (`fast-rtps.domain.id` in `rtc.conf` and `fast-rtps.topic`
in the preconnect are not applied), so the cases run one after the other
on that topic.

```sh
interop/openrtm.sh                                   # the Rust example
CPP=target/cpp/openrtm PYTHON=python3 interop/openrtm.sh
```

OpenRTM-aist 2.0.2 is built from its tag with `-DFASTRTPS_ENABLE=ON` in
the image `openrtm/devel-rtm:ubuntu22.04` (Fast DDS 2.6 of ROS 2 Humble);
it does not build with Fast CDR 2 (Ubuntu 24.04). A rustorb-dds reader must
get `COUNT` (default 5) of the numbers typed into ConsoleIn; ConsoleOut
must print `COUNT` of the samples a rustorb-dds writer sends. Both sides
are best effort, so the writer sends four times as many. The CI job
`openrtm` runs the script and keeps the logs as an artifact. What
OpenRTM-aist puts on DDS is in [docs/openrtm.md](../docs/openrtm.md).

| Date | rustorb-dds | OpenRTM-aist | Result |
|---|---|---|---|
| 2026-11-09 | rustorb-dds#48 | 2.0.2 with FastRTPSTransport (Fast DDS 2.6, ROS 2 Humble), `openrtm/devel-rtm:ubuntu22.04`, CI job `openrtm` | all 6 cases pass (Rust, C++, Python, both ways) |
