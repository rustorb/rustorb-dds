//! The ROS 2 graph as a participant sees it: the nodes, and the writers
//! and readers with the node each belongs to.
//!
//! It is put together from what DDS discovery (SEDP) tells of the
//! endpoints of the other participants, what those participants write on
//! `ros_discovery_info` (which node owns which endpoint, see
//! [`crate::node`]), and the nodes and endpoints of this participant.
//! An endpoint whose participant did not say which node owns it (a DDS
//! program that is not ROS 2, or the news has not come yet) has no node.
//!
//! [`RosParticipant::graph`](crate::RosParticipant::graph) gives the
//! graph as it is now;
//! [`RosParticipant::graph_condition`](crate::RosParticipant::graph_condition)
//! tells when it may have changed.

use std::collections::{BTreeMap, BTreeSet};

use std::time::Duration;

use rustorb_dds::{DurabilityKind, LivelinessKind, ReliabilityKind};

use crate::QosProfile;
use crate::names::{DdsTopic, InterfaceKind, TypeName, topic_from_dds};
use crate::user_data::UserData;

/// The names and types of topics or services: for each fully qualified
/// name, the types seen (`pkg/msg/Name`, `pkg/srv/Name`), in order.
pub type NamesAndTypes = BTreeMap<String, BTreeSet<String>>;

/// A node of the graph.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GraphNode {
    /// The namespace (`/` or `/a/b`).
    pub namespace: String,
    /// The name.
    pub name: String,
    /// The GID of its participant.
    pub participant_gid: [u8; 16],
    /// The security enclave of its participant (`/` without security),
    /// from the `enclave=...;` of the participant's USER_DATA. Empty when
    /// the participant did not say.
    pub enclave: String,
    /// Whether it is a node of this participant.
    pub local: bool,
}

/// HISTORY as the graph knows it. DDS discovery does not tell it: it is
/// known of the endpoints of this participant only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphHistory {
    /// Not known.
    Unknown,
    /// KEEP_LAST with this depth.
    KeepLast(usize),
    /// KEEP_ALL.
    KeepAll,
}

/// The QoS of a writer or reader of the graph: what DDS discovery tells
/// of it, or what it was made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointQos {
    /// RELIABILITY.
    pub reliability: ReliabilityKind,
    /// DURABILITY.
    pub durability: DurabilityKind,
    /// HISTORY.
    pub history: GraphHistory,
    /// The period of DEADLINE; `None` is infinite.
    pub deadline: Option<Duration>,
    /// The duration of LIFESPAN; `None` is infinite.
    pub lifespan: Option<Duration>,
    /// The kind of LIVELINESS.
    pub liveliness: LivelinessKind,
    /// The lease duration of LIVELINESS; `None` is infinite.
    pub liveliness_lease: Option<Duration>,
}

impl From<&QosProfile> for EndpointQos {
    /// The QoS of an endpoint made with `qos`: no deadline, no lifespan,
    /// AUTOMATIC liveliness without a lease.
    fn from(qos: &QosProfile) -> EndpointQos {
        EndpointQos {
            reliability: if qos.reliable {
                ReliabilityKind::Reliable
            } else {
                ReliabilityKind::BestEffort
            },
            durability: if qos.transient_local {
                DurabilityKind::TransientLocal
            } else {
                DurabilityKind::Volatile
            },
            history: match qos.depth {
                Some(depth) => GraphHistory::KeepLast(depth),
                None => GraphHistory::KeepAll,
            },
            deadline: None,
            lifespan: None,
            liveliness: LivelinessKind::Automatic,
            liveliness_lease: None,
        }
    }
}

/// A DDS writer or reader of the graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEndpoint {
    /// Its GID: the 16 octets of its GUID.
    pub gid: [u8; 16],
    /// The GID of its participant.
    pub participant_gid: [u8; 16],
    /// A writer (a publisher, the requests of a client, the replies of a
    /// service), or else a reader.
    pub writer: bool,
    /// The DDS topic name (`rt/chatter`).
    pub dds_topic: String,
    /// The DDS type name (`std_msgs::msg::dds_::String_`).
    pub dds_type: String,
    /// Its QoS.
    pub qos: EndpointQos,
    /// USER_DATA (`typehash=...;`).
    pub user_data: Vec<u8>,
    /// The namespace and the name of its node, when known.
    pub node: Option<(String, String)>,
    /// Whether it is an endpoint of this participant.
    pub local: bool,
}

impl GraphEndpoint {
    /// What its DDS topic is in ROS 2, if ROS 2 made it.
    pub fn ros_topic(&self) -> Option<DdsTopic> {
        topic_from_dds(&self.dds_topic)
    }

    /// Its type as ROS 2 names it: `pkg/msg/Name`, and `pkg/srv/Name`
    /// for the requests and replies of a service. The DDS name when it
    /// is not a ROS 2 type.
    pub fn ros_type(&self) -> String {
        let Some(mut t) = TypeName::from_dds_name(&self.dds_type) else {
            return self.dds_type.clone();
        };
        if t.kind == InterfaceKind::Service {
            for suffix in ["_Request", "_Response"] {
                if let Some(base) = t.name.strip_suffix(suffix) {
                    t.name = base.to_string();
                    break;
                }
            }
        }
        t.to_string()
    }

    /// Its USER_DATA, parsed.
    pub fn user_data(&self) -> UserData {
        UserData::parse(&self.user_data)
    }

    fn of_node(&self, namespace: &str, name: &str) -> bool {
        self.node
            .as_ref()
            .is_some_and(|(ns, n)| ns == namespace && n == name)
    }
}

/// The ROS 2 graph at one time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    /// The nodes, those of this participant first.
    pub nodes: Vec<GraphNode>,
    /// The writers and readers, those of this participant first.
    pub endpoints: Vec<GraphEndpoint>,
}

/// Which endpoints of a service or of a node are meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Publisher,
    Subscription,
    Service,
    Client,
}

impl Graph {
    /// The name and the namespace of each node, in order, each once.
    pub fn node_names(&self) -> Vec<(String, String)> {
        let set: BTreeSet<(String, String)> = self
            .nodes
            .iter()
            .map(|n| (n.name.clone(), n.namespace.clone()))
            .collect();
        set.into_iter().collect()
    }

    /// The ROS 2 name of the endpoint's topic or service, if it is on
    /// `side`: a service is the reader of the requests, a client their
    /// writer (the replies are not counted, as each has both).
    fn name_on(e: &GraphEndpoint, side: Side) -> Option<String> {
        match (e.ros_topic()?, side, e.writer) {
            (DdsTopic::Topic(n), Side::Publisher, true)
            | (DdsTopic::Topic(n), Side::Subscription, false)
            | (DdsTopic::Request(n), Side::Service, false)
            | (DdsTopic::Request(n), Side::Client, true) => Some(n),
            _ => None,
        }
    }

    fn names_and_types(&self, sides: &[Side], node: Option<(&str, &str)>) -> NamesAndTypes {
        let mut out = NamesAndTypes::new();
        for e in &self.endpoints {
            if node.is_some_and(|(ns, n)| !e.of_node(ns, n)) {
                continue;
            }
            if let Some(name) = sides.iter().find_map(|s| Graph::name_on(e, *s)) {
                out.entry(name).or_default().insert(e.ros_type());
            }
        }
        out
    }

    /// The ROS 2 topics with a publisher or a subscription, and their
    /// types.
    pub fn topic_names_and_types(&self) -> NamesAndTypes {
        self.names_and_types(&[Side::Publisher, Side::Subscription], None)
    }

    /// The ROS 2 services with a server or a client, and their types.
    pub fn service_names_and_types(&self) -> NamesAndTypes {
        self.names_and_types(&[Side::Service, Side::Client], None)
    }

    /// The topics the node publishes, and their types.
    pub fn publisher_names_and_types_by_node(&self, namespace: &str, name: &str) -> NamesAndTypes {
        self.names_and_types(&[Side::Publisher], Some((namespace, name)))
    }

    /// The topics the node subscribes to, and their types.
    pub fn subscriber_names_and_types_by_node(&self, namespace: &str, name: &str) -> NamesAndTypes {
        self.names_and_types(&[Side::Subscription], Some((namespace, name)))
    }

    /// The services the node serves, and their types.
    pub fn service_names_and_types_by_node(&self, namespace: &str, name: &str) -> NamesAndTypes {
        self.names_and_types(&[Side::Service], Some((namespace, name)))
    }

    /// The services the node is a client of, and their types.
    pub fn client_names_and_types_by_node(&self, namespace: &str, name: &str) -> NamesAndTypes {
        self.names_and_types(&[Side::Client], Some((namespace, name)))
    }

    fn on(&self, side: Side, full_name: &str) -> Vec<&GraphEndpoint> {
        self.endpoints
            .iter()
            .filter(|e| Graph::name_on(e, side).as_deref() == Some(full_name))
            .collect()
    }

    /// The publishers of the ROS 2 topic `full_name` (`/chatter`).
    pub fn publishers(&self, full_name: &str) -> Vec<&GraphEndpoint> {
        self.on(Side::Publisher, full_name)
    }

    /// The subscriptions to the ROS 2 topic `full_name`.
    pub fn subscriptions(&self, full_name: &str) -> Vec<&GraphEndpoint> {
        self.on(Side::Subscription, full_name)
    }

    /// The servers of the ROS 2 service `full_name`: the readers of its
    /// requests.
    pub fn services(&self, full_name: &str) -> Vec<&GraphEndpoint> {
        self.on(Side::Service, full_name)
    }

    /// The clients of the ROS 2 service `full_name`: the writers of its
    /// requests.
    pub fn clients(&self, full_name: &str) -> Vec<&GraphEndpoint> {
        self.on(Side::Client, full_name)
    }

    /// The writers (or the readers) of the DDS topic `dds_topic`, for
    /// topics that are not ROS 2's.
    pub fn dds_endpoints(&self, dds_topic: &str, writers: bool) -> Vec<&GraphEndpoint> {
        self.endpoints
            .iter()
            .filter(|e| e.writer == writers && e.dds_topic == dds_topic)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(gid: u8, writer: bool, topic: &str, ty: &str, node: Option<&str>) -> GraphEndpoint {
        GraphEndpoint {
            gid: [gid; 16],
            participant_gid: [0; 16],
            writer,
            dds_topic: topic.into(),
            dds_type: ty.into(),
            qos: EndpointQos::from(&QosProfile::DEFAULT),
            user_data: Vec::new(),
            node: node.map(|n| ("/".to_string(), n.to_string())),
            local: false,
        }
    }

    #[test]
    fn names_types_and_counts() {
        const STRING: &str = "std_msgs::msg::dds_::String_";
        const REQUEST: &str = "example_interfaces::srv::dds_::AddTwoInts_Request_";
        const RESPONSE: &str = "example_interfaces::srv::dds_::AddTwoInts_Response_";
        let g = Graph {
            nodes: vec![
                GraphNode {
                    namespace: "/".into(),
                    name: "talker".into(),
                    participant_gid: [0; 16],
                    enclave: "/".into(),
                    local: false,
                },
                GraphNode {
                    namespace: "/".into(),
                    name: "server".into(),
                    participant_gid: [0; 16],
                    enclave: "/".into(),
                    local: false,
                },
            ],
            endpoints: vec![
                endpoint(1, true, "rt/chatter", STRING, Some("talker")),
                endpoint(2, false, "rt/chatter", STRING, None),
                endpoint(3, false, "rq/add_two_intsRequest", REQUEST, Some("server")),
                endpoint(4, true, "rr/add_two_intsReply", RESPONSE, Some("server")),
                endpoint(5, true, "rq/add_two_intsRequest", REQUEST, Some("talker")),
                endpoint(6, false, "rr/add_two_intsReply", RESPONSE, Some("talker")),
                endpoint(7, true, "plain_dds", "Shape", None),
            ],
        };
        assert_eq!(
            g.node_names(),
            [("server".into(), "/".into()), ("talker".into(), "/".into())]
        );
        let one = |name: &str, ty: &str| -> NamesAndTypes {
            [(name.to_string(), [ty.to_string()].into())].into()
        };
        assert_eq!(
            g.topic_names_and_types(),
            one("/chatter", "std_msgs/msg/String")
        );
        let service = one("/add_two_ints", "example_interfaces/srv/AddTwoInts");
        assert_eq!(g.service_names_and_types(), service);
        assert_eq!(g.publishers("/chatter").len(), 1);
        assert_eq!(g.subscriptions("/chatter").len(), 1);
        assert_eq!(g.services("/add_two_ints")[0].gid, [3; 16]);
        assert_eq!(g.clients("/add_two_ints")[0].gid, [5; 16]);
        assert_eq!(
            g.publisher_names_and_types_by_node("/", "talker"),
            one("/chatter", "std_msgs/msg/String")
        );
        assert!(
            g.subscriber_names_and_types_by_node("/", "talker")
                .is_empty()
        );
        assert_eq!(g.service_names_and_types_by_node("/", "server"), service);
        assert_eq!(g.client_names_and_types_by_node("/", "talker"), service);
        assert!(g.client_names_and_types_by_node("/", "server").is_empty());
        assert_eq!(g.dds_endpoints("plain_dds", true)[0].ros_type(), "Shape");
        assert!(g.dds_endpoints("plain_dds", true)[0].ros_topic().is_none());
    }
}
