"""Entities, QoS, instances, conditions and listeners.

The Python tests use domains 20 to 40, and 88.
Domains above 166 have ports in the range Windows may reserve (49152 and
up), where binding fails with WSAEACCES."""

import gc
import os
import threading
import time

import pytest

import rustorb_dds as dds


@dds.struct("Keyed::Shape", extensibility="appendable")
class Shape:
    id: dds.key(dds.uint32)
    index: dds.uint32
    message: dds.string(100)


RELIABLE = dds.Qos(reliability="reliable", history="keep_all")


def pair(domain, reader_qos=RELIABLE, writer_qos=RELIABLE, **kw):
    p = dds.DomainParticipant(domain, localhost=True)
    topic = p.create_topic("Shapes", Shape)
    reader = p.create_subscriber(**kw).create_datareader(topic, reader_qos)
    writer = p.create_publisher(**kw).create_datawriter(topic, writer_qos)
    assert writer.wait_for_subscriptions(1, 5.0)
    assert reader.wait_for_publications(1, 5.0)
    return p, writer, reader


def test_instances_and_dispose():
    _, w, r = pair(30)
    for i in range(3):
        w.write(Shape(i % 2, i, "m%d" % i))
    w.dispose(Shape(0))
    w.wait_for_acknowledgments(5.0)
    h0 = r.lookup_instance(Shape(0))
    assert h0 is not None and h0 == w.lookup_instance(Shape(0))
    assert r.get_key_value(h0).id == 0
    one = r.take(instance=r.lookup_instance(Shape(1)))
    assert [s.data.index for s in one] == [1]
    rest = r.take()
    assert [s.data.index for s in rest if s.info.valid_data] == [0, 2]
    disposed = [s for s in rest if not s.info.valid_data]
    assert len(disposed) == 1 and disposed[0].data is None
    assert disposed[0].info.instance_state == "not_alive_disposed"


def test_read_states():
    _, w, r = pair(31)
    w.write(Shape(1, 1, "a"))
    w.wait_for_acknowledgments(5.0)
    assert r.wait_for_data(5.0)
    assert len(r.read()) == 1
    assert r.read(sample_states=["not_read"]) == []
    assert len(r.take(sample_states=["read"])) == 1
    with pytest.raises(ValueError):
        r.read(sample_states=["bogus"])
    # max_samples: the first to arrive; the others stay as they were.
    for i in (2, 3, 4):
        w.write(Shape(1, i, "b"))
    w.wait_for_acknowledgments(5.0)
    assert [s.data.index for s in r.read(max_samples=1)] == [2]
    assert [s.data.index for s in r.take(sample_states=["not_read"],
                                         max_samples=1)] == [3]
    assert r.take(max_samples=0) == []
    assert [s.data.index for s in r.take()] == [2, 4]


def test_waitset_conditions():
    _, w, r = pair(32)
    ws = dds.WaitSet()
    guard = dds.GuardCondition()
    rc = r.create_readcondition(sample_states=["not_read"])
    sc = r.status_condition
    sc.set_enabled_statuses(dds.StatusMask.DATA_AVAILABLE)
    assert sc.enabled_statuses == dds.StatusMask.DATA_AVAILABLE
    for c in (guard, rc, sc):
        ws.attach_condition(c)
    with pytest.raises(TimeoutError):
        ws.wait(0.1)
    w.write(Shape(1, 1, "a"))
    active = ws.wait(5.0)
    assert rc in active
    assert [s.data.index for s in r.take_w_condition(rc)] == [1]
    guard.set_trigger_value(True)
    assert guard in ws.wait(1.0)


class ReaderListener(dds.DataReaderListener):
    def __init__(self):
        self.data = threading.Event()
        self.matched = []

    def on_data_available(self, reader):
        self.data.set()

    def on_subscription_matched(self, reader, status):
        self.matched.append(status.current_count)


class WriterListener(dds.DataWriterListener):
    def __init__(self):
        self.matched = threading.Event()

    def on_publication_matched(self, writer, status):
        if status.current_count:
            self.matched.set()


def test_listeners():
    p = dds.DomainParticipant(33, localhost=True)
    topic = p.create_topic("Shapes", Shape)
    rl, wl = ReaderListener(), WriterListener()
    r = p.create_subscriber().create_datareader(topic, RELIABLE, listener=rl)
    w = p.create_publisher().create_datawriter(topic, RELIABLE, listener=wl)
    assert wl.matched.wait(5.0)
    w.write(Shape(3, 3, "x"))
    assert rl.data.wait(5.0)
    assert 1 in rl.matched
    assert r.subscription_matched_status().current_count == 1
    assert w.publication_matched_status().current_count == 1
    r.set_listener(None)


def test_partitions_and_incompatible_qos():
    p = dds.DomainParticipant(34, localhost=True)
    topic = p.create_topic("Shapes", Shape)
    r = p.create_subscriber(partition=["a*"]).create_datareader(topic, RELIABLE)
    w = p.create_publisher(partition=["abc"]).create_datawriter(topic, RELIABLE)
    assert w.wait_for_subscriptions(1, 5.0)
    other = p.create_publisher(partition=["x"]).create_datawriter(topic, RELIABLE)
    assert not other.wait_for_subscriptions(1, 0.5)
    be = p.create_publisher(partition=["abc"]).create_datawriter(
        topic, dds.Qos(reliability="best_effort"))
    assert not be.wait_for_subscriptions(1, 1.0)
    assert be.offered_incompatible_qos_status().total_count >= 1


def test_transient_local_late_joiner():
    p = dds.DomainParticipant(35, localhost=True)
    topic = p.create_topic("Shapes", Shape)
    tl = dds.Qos(reliability="reliable", durability="transient_local", history=10)
    w = p.create_publisher().create_datawriter(topic, tl)
    for i in range(3):
        w.write(Shape(i, i, ""))
    r = p.create_subscriber().create_datareader(topic, tl)
    deadline = 50
    got = []
    while len(got) < 3 and deadline:
        r.wait_for_data(0.1)
        got += r.take()
        deadline -= 1
    assert sorted(s.data.index for s in got) == [0, 1, 2]


def test_lifespan_drops_expired_samples():
    lifespan = dds.Qos(reliability="reliable", history="keep_all", lifespan=2.0)
    p, w, r = pair(26, writer_qos=lifespan)
    # A source timestamp 10 s ago: expired before it arrives.
    w.write(Shape(1, 1, "old"), time.time() - 10)
    w.write(Shape(1, 2, "new"))
    w.wait_for_acknowledgments(5.0)
    assert [s.data.index for s in r.take()] == [2]


def test_discover_topic_type():
    p = dds.DomainParticipant(36, localhost=True)
    w = p.create_publisher().create_datawriter(p.create_topic("Shapes", Shape))
    q = dds.DomainParticipant(36, localhost=True)
    t = q.discover_topic_type("Shapes", 5.0)
    assert t == dds.type_of(Shape)
    r = q.create_subscriber().create_datareader(q.create_topic("Shapes", t), RELIABLE)
    assert w.wait_for_subscriptions(1, 5.0)
    w.write(Shape(9, 1, "dyn"))
    assert r.wait_for_data(5.0)
    assert r.take()[0].data == {"id": 9, "index": 1, "message": "dyn"}


def test_content_filtered_topic():
    p = dds.DomainParticipant(28, localhost=True)
    topic = p.create_topic("FilteredShapes", Shape)
    cft = p.create_contentfilteredtopic(
        "BigShapes", topic, "index > %0 AND message LIKE 'm%'", [2])
    assert cft.name == "BigShapes"
    assert cft.type_name == "Keyed::Shape"
    assert cft.related_topic is topic
    assert cft.expression_parameters == ["2"]
    reader = p.create_subscriber().create_datareader(cft, RELIABLE)
    writer = p.create_publisher().create_datawriter(topic, RELIABLE)
    assert writer.wait_for_subscriptions(1, 5.0)
    for i in range(6):
        writer.write(Shape(i, i, "x" if i == 4 else "m"))
    writer.wait_for_acknowledgments(5.0)
    assert reader.wait_for_data(5.0)
    got = []
    for _ in range(50):
        got += [s.data.index for s in reader.take() if s.data]
        if len(got) >= 2:
            break
        threading.Event().wait(0.05)
    assert got == [3, 5]
    cft.set_expression_parameters(["4"])
    assert cft.expression_parameters == ["4"]
    with pytest.raises(ValueError):
        cft.set_expression_parameters([])
    with pytest.raises(ValueError):
        p.create_contentfilteredtopic("Bad", topic, "nope = 1")


def test_requester_and_replier():
    p = dds.DomainParticipant(29, localhost=True)
    requests = p.create_topic("Double_Request", Shape)
    replies = p.create_topic("Double_Reply", Shape)
    replier = dds.Replier(p, requests, replies, instance_name="double")
    requester = dds.Requester(p, requests, replies)
    assert requester.wait_for_service(5.0)

    def serve():
        done = 0
        while done < 2:
            for req, ident in replier.receive_requests(5.0):
                replier.send_reply(Shape(req.id, req.index * 2, "re"), ident)
                done += 1

    server = threading.Thread(target=serve)
    server.start()
    first = requester.send_request(Shape(1, 1, "one"))
    assert isinstance(first, dds.SampleIdentity)
    assert len(first.writer_guid) == 32
    assert requester.request(Shape(2, 2, "two"), 5.0).index == 4
    reply = requester.receive_reply(first, 5.0)
    assert (reply.index, reply.message) == (2, "re")
    with pytest.raises(TimeoutError):
        requester.receive_reply(first, 0.1)
    server.join()


class GroupLogger(dds.DomainParticipantListener):
    def __init__(self, name, log, notify=False):
        self.name, self.log, self.notify = name, log, notify

    def on_publication_matched(self, writer, status):
        assert writer.topic.name == "Grouped"
        self.log.append(f"{self.name}:publication_matched")

    def on_data_on_readers(self, subscriber):
        self.log.append(f"{self.name}:data_on_readers")
        if self.notify:
            subscriber.notify_datareaders()

    def on_data_available(self, reader):
        self.log.append(f"{self.name}:data_available")


def wait_for(f, timeout=5.0):
    import time
    end = time.monotonic() + timeout
    while not f():
        assert time.monotonic() < end
        time.sleep(0.01)


def test_group_listeners():
    p = dds.DomainParticipant(37, localhost=True)
    log = []
    p.set_listener(GroupLogger("participant", log),
                   dds.StatusMask.PUBLICATION_MATCHED)
    topic = p.create_topic("Grouped", Shape)
    publisher = p.create_publisher()
    publisher.set_listener(GroupLogger("publisher", log),
                           dds.StatusMask.PUBLICATION_MATCHED)
    w1 = publisher.create_datawriter(topic, RELIABLE)  # noqa: F841
    w2 = p.create_publisher().create_datawriter(topic, RELIABLE)
    subscriber = p.create_subscriber()
    subscriber.set_listener(GroupLogger("subscriber", log, notify=True),
                            dds.StatusMask.DATA_ON_READERS)
    r = subscriber.create_datareader(
        topic, RELIABLE, listener=GroupLogger("reader", log),
        mask=dds.StatusMask.DATA_AVAILABLE)
    wait_for(lambda: "publisher:publication_matched" in log
             and "participant:publication_matched" in log)
    w2.write(Shape(1, 1, "x"))
    wait_for(lambda: "reader:data_available" in log)
    i = log.index("subscriber:data_on_readers")
    assert log.index("reader:data_available") > i
    assert len(r.take()) == 1
    p.set_listener(None)
    subscriber.set_listener(None)


CERTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                     "crates", "rustorb-dds-security", "tests", "certs")


def secure_properties(who):
    f = lambda n: "file:" + os.path.normpath(os.path.join(CERTS, n))  # noqa: E731
    return {
        "dds.sec.auth.identity_ca": f("identity_ca.pem"),
        "dds.sec.auth.identity_certificate": f(who + "_cert.pem"),
        "dds.sec.auth.private_key": f(who + "_key.pem"),
        "dds.sec.access.permissions_ca": f("permissions_ca.pem"),
        "dds.sec.access.governance": f("governance.p7s"),
        "dds.sec.access.permissions": f("permissions_%s.p7s" % who),
    }


def test_security_from_properties():
    # Some of the dds.sec properties only: refused.
    with pytest.raises(RuntimeError, match="dds.sec.access.permissions"):
        dds.DomainParticipant(38, localhost=True,
                              properties={"dds.sec.auth.identity_ca": "file:/x"})
    # A protected topic (Square* in the governance) between two
    # participants that authenticate each other.
    p1 = dds.DomainParticipant(38, localhost=True,
                               properties=secure_properties("p1"))
    p2 = dds.DomainParticipant(38, localhost=True,
                               properties=list(secure_properties("p2").items()))
    w = p1.create_publisher().create_datawriter(
        p1.create_topic("Square_py", Shape), RELIABLE)
    r = p2.create_subscriber().create_datareader(
        p2.create_topic("Square_py", Shape), RELIABLE)
    assert w.wait_for_subscriptions(1, 10.0)
    w.write(Shape(1, 1, "secret"))
    assert r.wait_for_data(10.0)
    assert [s.data.message for s in r.take()] == ["secret"]


def _take_indices(r, n):
    got = []
    deadline = 50
    while len(got) < n and deadline:
        r.wait_for_data(0.1)
        got += [s for s in r.take() if s.data is not None]
        deadline -= 1
    return sorted((s.data.id, s.data.index) for s in got)


def test_transient_and_persistent(tmp_path):
    props = {"rustorb.dds.persistence.directory": str(tmp_path)}
    late = dds.Qos(reliability="reliable", durability="transient", history="keep_all")
    p = dds.DomainParticipant(88, localhost=True, properties=props)
    topic = p.create_topic("Durable", Shape)
    qos = dds.Qos(durability="transient", history=5, service_history=2)
    w = p.create_publisher().create_datawriter(topic, qos)
    for i in range(4):
        w.write(Shape(1, i, ""))
    del w
    gc.collect()
    r = p.create_subscriber().create_datareader(topic, late)
    assert _take_indices(r, 2) == [(1, 2), (1, 3)]
    # PERSISTENT: taken up by a writer of a participant created later.
    qos = dds.Qos(durability="persistent", history=5, service_history=2)
    w = p.create_publisher().create_datawriter(topic, qos)
    w.write(Shape(2, 7, ""))
    del w, r, topic, p
    gc.collect()
    q = dds.DomainParticipant(88, localhost=True, properties=props)
    topic = q.create_topic("Durable", Shape)
    w = q.create_publisher().create_datawriter(topic, qos)
    assert list(tmp_path.iterdir())
    r = q.create_subscriber().create_datareader(topic, late)
    assert _take_indices(r, 1) == [(2, 7)]
