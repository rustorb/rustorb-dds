//! ROS 2 nodes between two participants: messages as values, the type
//! hash and other entries in USER_DATA, the writer of a sample, and the
//! nodes on `ros_discovery_info`.

use std::time::{Duration, Instant};

use rustorb_dds::{DataReader, DynamicData, ParticipantConfig};
use rustorb_dds_ros2::node::{DISCOVERY_INFO_TOPIC, DISCOVERY_INFO_TYPE};
use rustorb_dds_ros2::{QosProfile, RosParticipant, TypeLibrary, UserData, Value};

fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A participant on the loopback interface only, as the other tests
/// (multicast on the other interfaces of CI hosts is unreliable).
fn ros_participant(domain: u32) -> RosParticipant {
    RosParticipant::with_config(ParticipantConfig::localhost(domain)).unwrap()
}

fn string_type() -> rustorb_dds_ros2::MessageType {
    let mut l = TypeLibrary::new();
    l.add_text("std_msgs/msg/String", "string data\n").unwrap();
    l.message("std_msgs/msg/String").unwrap()
}

#[test]
fn talk_and_listen() {
    let ty = string_type();
    let talker = ros_participant(71);
    let listener = ros_participant(71);
    let tn = talker.create_node("/demo", "talker").unwrap();
    let ln = listener.create_node("/demo", "listener").unwrap();
    let mut extra = UserData::new();
    extra.set("juiz", "1234");
    let publisher = tn
        .create_publisher("chatter", &ty, &QosProfile::DEFAULT, &extra)
        .unwrap();
    assert_eq!(publisher.topic(), "/demo/chatter");
    let subscription = ln
        .create_subscription("/demo/chatter", &ty, &QosProfile::DEFAULT, &UserData::new())
        .unwrap();
    assert!(
        subscription
            .reader()
            .wait_for_publications(1, Duration::from_secs(10))
    );
    assert!(
        publisher
            .writer()
            .wait_for_subscriptions(1, Duration::from_secs(10))
    );
    let hello = Value::Struct(vec![(
        "data".into(),
        Value::String("Hello World: 1".into()),
    )]);
    publisher.publish(&hello).unwrap();
    let (got, info) = wait_for(Duration::from_secs(10), || {
        subscription.take().unwrap().pop()
    });
    assert_eq!(got, hello);
    // The writer, as discovered: its USER_DATA has the type hash and the
    // other entry.
    let writer = listener.writer_of(&info).expect("the writer is known");
    assert_eq!(writer.topic_name, "rt/demo/chatter");
    assert_eq!(writer.type_name, "std_msgs::msg::dds_::String_");
    assert_eq!(writer.guid.to_bytes(), publisher.gid());
    assert_eq!(writer.participant_guid.to_bytes(), talker.gid());
    let ud = UserData::parse(&writer.user_data);
    assert_eq!(
        ud.type_hash().unwrap().to_string(),
        "RIHS01_df668c740482bbd48fb39d76a70dfd4bd59db1288021743503259e948f6b1a18"
    );
    assert_eq!(ud.get("juiz"), Some("1234"));
    // The talker sees the listener's reader.
    let readers = talker
        .participant()
        .discovered_subscriptions(Some("rt/demo/chatter"));
    assert_eq!(readers.len(), 1);
    assert_eq!(readers[0].guid.to_bytes(), subscription.gid());
    assert!(
        publisher
            .publish(&Value::Struct(vec![("data".into(), Value::Int(1))]))
            .is_err()
    );
}

/// A node announced: namespace, name, reader GIDs, writer GIDs.
type Announced = (String, String, Vec<Vec<u8>>, Vec<Vec<u8>>);

/// The nodes `info` announces.
fn nodes(info: &Value) -> Vec<Announced> {
    let gids = |v: &Value| match v {
        Value::List(l) => l
            .iter()
            .map(|g| match g.get("data") {
                Some(Value::Bytes(b)) => b.clone(),
                other => panic!("a gid: {other:?}"),
            })
            .collect(),
        other => panic!("gids: {other:?}"),
    };
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => s.clone(),
        other => panic!("a string: {other:?}"),
    };
    match info.get("node_entities_info_seq") {
        Some(Value::List(l)) => l
            .iter()
            .map(|n| {
                (
                    text(n.get("node_namespace")),
                    text(n.get("node_name")),
                    gids(n.get("reader_gid_seq").unwrap()),
                    gids(n.get("writer_gid_seq").unwrap()),
                )
            })
            .collect(),
        other => panic!("nodes: {other:?}"),
    }
}

#[test]
fn discovery_info() {
    let ty = string_type();
    let info_type = TypeLibrary::new().message(DISCOVERY_INFO_TYPE).unwrap();
    // What another participant (ROS 2) reads.
    let ros =
        rustorb_dds::DomainParticipant::with_config(ParticipantConfig::localhost(72)).unwrap();
    let topic = ros
        .create_dynamic_topic(DISCOVERY_INFO_TOPIC, info_type.dynamic_type())
        .unwrap();
    let reader: DataReader<DynamicData> = ros
        .create_subscriber()
        .unwrap()
        .create_datareader_with_qos(&topic, QosProfile::TRANSIENT_LOCAL.reader_qos(Vec::new()))
        .unwrap();
    let participant = ros_participant(72);
    let mut last: Option<Value> = None;
    let mut latest = |want: &dyn Fn(&Value) -> bool| -> Value {
        wait_for(Duration::from_secs(10), || {
            for s in reader.take() {
                if let Some(d) = s.data {
                    last = Some(info_type.from_data(&d).unwrap());
                }
            }
            last.clone().filter(|v| want(v))
        })
    };
    let node = participant.create_node("/", "talker").unwrap();
    let publisher = node
        .create_publisher("chatter", &ty, &QosProfile::DEFAULT, &UserData::new())
        .unwrap();
    let pub_gid = publisher.gid().to_vec();
    let v = latest(&|v| nodes(v).iter().any(|n| n.3.len() == 1));
    assert_eq!(
        v.get("gid").unwrap().get("data"),
        Some(&Value::Bytes(participant.gid().to_vec()))
    );
    let n = nodes(&v);
    assert_eq!(n.len(), 1);
    assert_eq!((n[0].0.as_str(), n[0].1.as_str()), ("/", "talker"));
    assert_eq!(n[0].3, vec![pub_gid]);
    assert!(n[0].2.is_empty());
    let other = participant.create_node("/robot", "listener").unwrap();
    let sub = other
        .create_subscription("chatter", &ty, &QosProfile::SENSOR_DATA, &UserData::new())
        .unwrap();
    assert_eq!(sub.topic(), "/robot/chatter");
    let v = latest(&|v| nodes(v).len() == 2 && nodes(v)[1].2.len() == 1);
    assert_eq!(nodes(&v)[1].2, vec![sub.gid().to_vec()]);
    // Endpoints and nodes dropped are taken out.
    drop(publisher);
    latest(&|v| nodes(v)[0].3.is_empty());
    drop(sub);
    drop(other);
    let v = latest(&|v| nodes(v).len() == 1);
    assert_eq!(nodes(&v)[0].1, "talker");
}

/// The graph (#156): the nodes and endpoints of another participant
/// with their nodes, the participant's own, the condition, and what is
/// gone.
#[test]
fn the_graph_of_two_participants() {
    use rustorb_dds::{Condition, WaitSet};
    const WAIT: Duration = Duration::from_secs(10);
    let ty = string_type();
    let a = ros_participant(74);
    let b = ros_participant(74);
    let condition = b.graph_condition();
    let waitset = WaitSet::new();
    waitset
        .attach_condition(Condition::from(condition.clone()))
        .unwrap();
    // The graph of `b` once `f` holds, read each time the condition
    // says it may have changed.
    let graph_when = |f: &dyn Fn(&rustorb_dds_ros2::Graph) -> bool| {
        let deadline = Instant::now() + WAIT;
        loop {
            condition.set_trigger_value(false);
            let g = b.graph().unwrap();
            if f(&g) {
                return g;
            }
            assert!(Instant::now() < deadline, "timed out: {g:#?}");
            let _ = waitset.wait(Duration::from_millis(500));
        }
    };

    let talker = a.create_node("/demo", "talker").unwrap();
    let publisher = talker
        .create_publisher("chatter", &ty, &QosProfile::DEFAULT, &UserData::new())
        .unwrap();
    let listener = b.create_node("/", "listener").unwrap();
    let subscription = listener
        .create_subscription(
            "/demo/chatter",
            &ty,
            &QosProfile::SENSOR_DATA,
            &UserData::new(),
        )
        .unwrap();

    let g = graph_when(&|g| {
        g.publishers("/demo/chatter")
            .iter()
            .any(|e| e.node.is_some())
    });
    assert_eq!(
        g.node_names(),
        [
            ("listener".to_string(), "/".to_string()),
            ("talker".to_string(), "/demo".to_string())
        ]
    );
    assert!(g.nodes.iter().any(|n| n.local && n.name == "listener"));
    assert!(g.nodes.iter().any(|n| !n.local && n.name == "talker"));
    let types = g.topic_names_and_types();
    assert_eq!(
        types["/demo/chatter"].iter().collect::<Vec<_>>(),
        ["std_msgs/msg/String"]
    );
    let p = g.publishers("/demo/chatter");
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].gid, publisher.gid());
    assert_eq!(p[0].participant_gid, a.gid());
    assert!(!p[0].local);
    assert_eq!(p[0].node, Some(("/demo".into(), "talker".into())));
    assert_eq!(p[0].qos.reliability, rustorb_dds::ReliabilityKind::Reliable);
    // What discovery tells of the QoS of another participant's writer:
    // no history.
    assert_eq!(p[0].qos.history, rustorb_dds_ros2::GraphHistory::Unknown);
    assert_eq!(p[0].qos.deadline, None);
    assert_eq!(p[0].qos.liveliness, rustorb_dds::LivelinessKind::Automatic);
    // The enclave of each node is that of its participant.
    assert!(g.nodes.iter().all(|n| n.enclave == "/"));
    assert_eq!(p[0].user_data().type_hash(), Some(ty.type_hash()));
    let s = g.subscriptions("/demo/chatter");
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].gid, subscription.gid());
    assert!(s[0].local);
    assert_eq!(s[0].node, Some(("/".into(), "listener".into())));
    assert_eq!(
        s[0].qos.reliability,
        rustorb_dds::ReliabilityKind::BestEffort
    );
    assert_eq!(
        s[0].qos.history,
        rustorb_dds_ros2::GraphHistory::KeepLast(5)
    );
    assert_eq!(
        g.publisher_names_and_types_by_node("/demo", "talker").len(),
        1
    );
    assert_eq!(
        g.subscriber_names_and_types_by_node("/", "listener").len(),
        1
    );
    assert!(g.service_names_and_types().is_empty());

    // The publisher dropped, then the node, then the participant.
    drop(publisher);
    let g = graph_when(&|g| g.publishers("/demo/chatter").is_empty());
    assert!(g.nodes.iter().any(|n| n.name == "talker"));
    drop(talker);
    graph_when(&|g| !g.nodes.iter().any(|n| n.name == "talker"));
    drop(a);
    let g = graph_when(&|g| g.endpoints.iter().all(|e| e.local));
    assert_eq!(g.subscriptions("/demo/chatter").len(), 1);
}
