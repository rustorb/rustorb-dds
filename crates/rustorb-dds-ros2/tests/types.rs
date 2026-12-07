//! Interface types from .msg and .srv files: their DDS types, their
//! descriptions and hashes, and values.

use rustorb_dds_ros2::library::EMPTY_MESSAGE_MEMBER;
use rustorb_dds_ros2::type_description::field_type;
use rustorb_dds_ros2::{Error, TypeLibrary, Value};
use rustorb_xtypes::dynamic::DynamicData;

fn library() -> TypeLibrary {
    let mut l = TypeLibrary::new();
    l.add_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/msgs"));
    l
}

#[test]
fn dds_type() {
    let m = library().message("demo_msgs/msg/Everything").unwrap();
    let ty = m.dynamic_type();
    assert_eq!(ty.get_name(), "demo_msgs::msg::dds_::Everything_");
    assert_eq!(ty.get_member_count(), 19);
    assert_eq!(ty.get_member_by_name("stamp").unwrap().get_id(), 17);
    let point = library().message("demo_msgs/Point").unwrap();
    assert_eq!(
        point.dynamic_type().get_name(),
        "demo_msgs::msg::dds_::Point_"
    );
    assert_eq!(m.constants().len(), 2);
    assert_eq!(m.constants()[0].value, Value::UInt(1));
    assert_eq!(m.constants()[1].value, Value::String("hi # there".into()));
}

#[test]
fn description() {
    let m = library().message("demo_msgs/msg/Everything").unwrap();
    let d = m.type_description();
    assert_eq!(d.type_description.type_name, "demo_msgs/msg/Everything");
    let names: Vec<&str> = d
        .referenced_type_descriptions
        .iter()
        .map(|r| r.type_name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "demo_msgs/msg/Empty",
            "demo_msgs/msg/Point",
            "other_msgs/msg/Stamp"
        ]
    );
    let f = |name: &str| {
        d.type_description
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .field_type
            .clone()
    };
    assert_eq!(f("c").type_id, field_type::UINT8);
    assert_eq!(f("b").type_id, field_type::BYTE);
    assert_eq!(f("short").type_id, field_type::BOUNDED_STRING);
    assert_eq!(f("short").string_capacity, 4);
    assert_eq!(
        f("fixed").type_id,
        field_type::INT32 + field_type::ARRAY_OFFSET
    );
    assert_eq!(f("fixed").capacity, 3);
    assert_eq!(
        f("octets").type_id,
        field_type::UINT8 + field_type::BOUNDED_SEQUENCE_OFFSET
    );
    assert_eq!(
        f("points").type_id,
        field_type::NESTED_TYPE + field_type::UNBOUNDED_SEQUENCE_OFFSET
    );
    assert_eq!(f("points").nested_type_name, "demo_msgs/msg/Point");
    let empty = &d.referenced_type_descriptions[0];
    assert_eq!(empty.fields.len(), 1);
    assert_eq!(empty.fields[0].name, EMPTY_MESSAGE_MEMBER);
    // Default values do not change the hash.
    assert!(m.type_hash().to_string().starts_with("RIHS01_"));
    let json = d.hashable_json();
    assert!(json.starts_with("{\"type_description\": {\"type_name\": \"demo_msgs/msg/Everything\", \"fields\": [{\"name\": \"flag\", \"type\": {\"type_id\": 15, \"capacity\": 0, \"string_capacity\": 0, \"nested_type_name\": \"\"}}"));
    assert!(!json.contains("default"));
}

#[test]
fn service() {
    let s = library().service("demo_msgs/srv/Scale").unwrap();
    assert_eq!(
        s.request().dynamic_type().get_name(),
        "demo_msgs::srv::dds_::Scale_Request_"
    );
    assert_eq!(
        s.response().dynamic_type().get_name(),
        "demo_msgs::srv::dds_::Scale_Response_"
    );
    let d = s.type_description();
    assert_eq!(d.type_description.type_name, "demo_msgs/srv/Scale");
    let fields: Vec<&str> = d
        .type_description
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(
        fields,
        ["request_message", "response_message", "event_message"]
    );
    let names: Vec<&str> = d
        .referenced_type_descriptions
        .iter()
        .map(|r| r.type_name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "builtin_interfaces/msg/Time",
            "demo_msgs/msg/Point",
            "demo_msgs/srv/Scale_Event",
            "demo_msgs/srv/Scale_Request",
            "demo_msgs/srv/Scale_Response",
            "service_msgs/msg/ServiceEventInfo",
        ]
    );
    let event = s.event();
    assert_eq!(event.fields()[1].name, "request");
    assert_eq!(
        s.request().default_value().get("factor"),
        Some(&Value::Float(2.0))
    );
}

#[test]
fn not_found() {
    assert!(matches!(
        library().message("demo_msgs/msg/Nope"),
        Err(Error::NotFound(_))
    ));
    let mut l = TypeLibrary::new();
    l.add_text("loop_msgs/msg/A", "B b\n").unwrap();
    l.add_text("loop_msgs/msg/B", "A a\n").unwrap();
    assert!(matches!(l.message("loop_msgs/msg/A"), Err(Error::Parse(_))));
    l.add_text("bad_msgs/msg/C", "int8 x 300\n").unwrap();
    assert!(matches!(l.message("bad_msgs/msg/C"), Err(Error::Parse(_))));
    l.add_text("bad_msgs/msg/D", "int8[2] x [1]\n").unwrap();
    assert!(matches!(l.message("bad_msgs/msg/D"), Err(Error::Parse(_))));
}

fn s(fields: Vec<(&str, Value)>) -> Value {
    Value::Struct(
        fields
            .into_iter()
            .map(|(n, v)| (n.to_string(), v))
            .collect(),
    )
}

#[test]
fn defaults() {
    let m = library().message("demo_msgs/msg/Everything").unwrap();
    let v = m.default_value();
    assert_eq!(v.get("flag"), Some(&Value::Bool(true)));
    assert_eq!(v.get("i8"), Some(&Value::Int(-8)));
    assert_eq!(v.get("u64"), Some(&Value::UInt(u64::MAX)));
    assert_eq!(v.get("s"), Some(&Value::String("def".into())));
    assert_eq!(
        v.get("fixed"),
        Some(&Value::List(vec![
            Value::Int(1),
            Value::Int(2),
            Value::Int(3)
        ]))
    );
    assert_eq!(
        v.get("names"),
        Some(&Value::List(vec![
            Value::String("a".into()),
            Value::String("b, c".into())
        ]))
    );
    assert_eq!(v.get("octets"), Some(&Value::Bytes(Vec::new())));
    assert_eq!(v.get("p").unwrap().get("z"), Some(&Value::Float(1.5)));
    assert_eq!(v.get("points"), Some(&Value::List(Vec::new())));
}

#[test]
fn values_round_trip() {
    let m = library().message("demo_msgs/msg/Everything").unwrap();
    let point = |x: f64| s(vec![("x", Value::Float(x)), ("y", Value::Float(-x))]);
    let v = s(vec![
        ("b", Value::UInt(255)),
        ("c", Value::UInt(65)),
        ("i32", Value::Int(-123456)),
        ("f32", Value::Float(0.5)),
        ("short", Value::String("abcd".into())),
        ("w", Value::String("ワイド".into())),
        (
            "floats",
            Value::List(vec![Value::Float(1.0), Value::Int(2)]),
        ),
        ("octets", Value::Bytes(vec![1, 2, 3])),
        ("p", point(1.0)),
        ("points", Value::List(vec![point(2.0), point(3.0)])),
        (
            "stamp",
            s(vec![("sec", Value::Int(10)), ("nanosec", Value::UInt(5))]),
        ),
    ]);
    let data = m.to_data(&v).unwrap();
    // Through the wire format and back.
    let payload = data
        .to_payload(rustorb_cdr::Encoding::Xcdr1, rustorb_cdr::ByteOrder::Little)
        .unwrap();
    let data = DynamicData::from_payload(m.dynamic_type(), &payload).unwrap();
    let back = m.from_data(&data).unwrap();
    assert_eq!(back.get("b"), Some(&Value::UInt(255)));
    assert_eq!(back.get("c"), Some(&Value::UInt(65)));
    assert_eq!(back.get("i32"), Some(&Value::Int(-123456)));
    assert_eq!(back.get("w"), Some(&Value::String("ワイド".into())));
    assert_eq!(
        back.get("floats"),
        Some(&Value::List(vec![Value::Float(1.0), Value::Float(2.0)]))
    );
    assert_eq!(back.get("octets"), Some(&Value::Bytes(vec![1, 2, 3])));
    assert_eq!(
        back.get("points").unwrap(),
        &Value::List(vec![
            s(vec![
                ("x", Value::Float(2.0)),
                ("y", Value::Float(-2.0)),
                ("z", Value::Float(1.5))
            ]),
            s(vec![
                ("x", Value::Float(3.0)),
                ("y", Value::Float(-3.0)),
                ("z", Value::Float(1.5))
            ]),
        ])
    );
    assert_eq!(back.get("stamp").unwrap().get("sec"), Some(&Value::Int(10)));
    // Fields left out keep their defaults.
    assert_eq!(back.get("flag"), Some(&Value::Bool(true)));
    assert_eq!(
        back.get("nothing").unwrap().get(EMPTY_MESSAGE_MEMBER),
        Some(&Value::UInt(0))
    );
}

#[test]
fn values_checked() {
    let m = library().message("demo_msgs/msg/Everything").unwrap();
    let bad = |field: &str, v: Value| {
        let r = m.to_data(&s(vec![(field, v)]));
        assert!(matches!(r, Err(Error::Value(_))), "{field}: {r:?}");
    };
    bad("i8", Value::Int(128));
    bad("i8", Value::Int(-129));
    bad("u16", Value::Int(-1));
    bad("u64", Value::Float(1.0));
    bad("flag", Value::Int(1));
    bad("f32", Value::Float(1e300));
    bad("short", Value::String("abcde".into()));
    bad("fixed", Value::List(vec![Value::Int(1)]));
    bad("octets", Value::Bytes(vec![0; 5]));
    bad("octets", Value::List(vec![Value::Int(256)]));
    bad("floats", Value::Bytes(vec![1]));
    bad("p", Value::Int(1));
    bad("nope", Value::Int(1));
    let r = m.to_data(&s(vec![("p", s(vec![("w", Value::Float(1.0))]))]));
    assert!(matches!(r, Err(Error::Value(e)) if e.contains("p")));
    let r = m.to_data(&s(vec![(
        "points",
        Value::List(vec![s(vec![]), s(vec![("x", Value::String("x".into()))])]),
    )]));
    assert!(matches!(r, Err(Error::Value(e)) if e.contains("points[1].x")));
    // A DynamicData of another type.
    let point = library().message("demo_msgs/msg/Point").unwrap();
    assert!(m.from_data(&point.new_data()).is_err());
}

#[test]
fn builtin_types() {
    let l = TypeLibrary::new();
    let info = l
        .message("rmw_dds_common/msg/ParticipantEntitiesInfo")
        .unwrap();
    assert_eq!(
        info.dynamic_type().get_name(),
        "rmw_dds_common::msg::dds_::ParticipantEntitiesInfo_"
    );
    let time = l.message("builtin_interfaces/msg/Time").unwrap();
    assert_eq!(time.fields().len(), 2);
}

#[test]
fn parts_of_services_and_actions_given_as_text() {
    // What a layer that has the parts of an action taken apart gives.
    let mut l = TypeLibrary::new();
    l.add_text("demo_msgs/action/Count_Goal", "int32 to\n")
        .unwrap();
    l.add_text(
        "demo_msgs/action/Count_SendGoal_Request",
        "uint8[16] goal_id\ndemo_msgs/action/Count_Goal goal\n",
    )
    .unwrap();
    let request = l.part("demo_msgs/action/Count_SendGoal_Request").unwrap();
    assert_eq!(
        request.dynamic_type().get_name(),
        "demo_msgs::action::dds_::Count_SendGoal_Request_"
    );
    let goal = l.part("demo_msgs/action/Count_Goal").unwrap();
    assert_eq!(
        goal.dynamic_type().get_name(),
        "demo_msgs::action::dds_::Count_Goal_"
    );
    assert_eq!(request.fields()[1].name, "goal");
    // A part nobody gave is not found, and is not a field of a message.
    assert!(l.part("demo_msgs/action/Count_Result").is_err());
    l.add_text("demo_msgs/msg/Bad", "demo_msgs/action/Count_Result r\n")
        .unwrap();
    assert!(matches!(
        l.message("demo_msgs/msg/Bad"),
        Err(Error::Parse(_))
    ));
}
