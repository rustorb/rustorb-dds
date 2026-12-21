//! TypeLookup with a ROS 2 node (rustorb-dds#159): a talker or a listener
//! on the topic `chatter` like the `ros2` example, but of a type that is
//! not quite ROS 2's `std_msgs/msg/String`: its `data` is a bounded
//! string (`string<bound>`, default 256). The TypeIdentifiers of the two
//! sides differ, so before the endpoints match, each side gets the
//! other's TypeObjects with the TypeLookup service (DDS-XTypes 1.3,
//! 7.6.3.3), and finds the types assignable.
//!
//! ```text
//! ros2_typelookup talker [domain [count [interval_ms [bound]]]]
//! ros2_typelookup listener [domain [count [timeout_s [bound]]]]
//! ros2_typelookup match-writer [domain [timeout_s [bound]]]
//! ros2_typelookup match-reader [domain [timeout_s [bound]]]
//! ```
//!
//! As in the `ros2` example, the talker waits for a listener and sends
//! "Hello World: 1", "Hello World: 2"...; the listener prints what it
//! hears and exits after `count` messages, or with an error after
//! `timeout_s` seconds. Both print, at the end, how many TypeObjects came
//! by TypeLookup.
//!
//! `match-writer` and `match-reader` only make a writer or a reader, and
//! exit once it has matched a remote endpoint whose TypeObjects came by
//! TypeLookup, or with an error after `timeout_s` seconds (default 30).
//! ROS 2 Lyrical's Fast DDS 3.6 gets the TypeObjects of this side too,
//! but does not match types that are not the same (black-box
//! observation), so with it only this side matches and no data flows.
//! A `bound` of 0 gives ROS 2's own type, with which no TypeLookup is
//! needed.

use std::time::{Duration, Instant};

use rustorb_dds::{
    DataReaderQos, DataWriterQos, DomainParticipant, DynamicData, DynamicDataFactory, DynamicType,
    DynamicTypeBuilderFactory, History, ParticipantConfig, Reliability,
};
use rustorb_xtypes::dynamic::{MemberDescriptor, TypeDescriptor};
use rustorb_xtypes::type_object::TK_STRUCTURE;
use rustorb_xtypes::types::Extensibility;

const TOPIC: &str = "rt/chatter";
const DEPTH: usize = 10;
const ENCLAVE: &[u8] = b"enclave=/;";

/// `std_msgs::msg::dds_::String_` with `string<bound> data`, FINAL like
/// the type that ROS 2 (Lyrical, with Fast DDS 3.6) announces.
fn string_type(bound: u32) -> Result<DynamicType, Box<dyn std::error::Error>> {
    let mut d = TypeDescriptor::new(TK_STRUCTURE, "std_msgs::msg::dds_::String_");
    d.extensibility_kind = Extensibility::Final;
    let mut b = DynamicTypeBuilderFactory::create_type(d)?;
    b.add_member(MemberDescriptor {
        name: "data".into(),
        id: 0,
        r#type: DynamicTypeBuilderFactory::create_string_type(bound)?.build()?,
        ..MemberDescriptor::default()
    })?;
    Ok(b.build()?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let role = args.get(1).map(String::as_str).unwrap_or("listener");
    let arg = |i: usize| -> Result<Option<u64>, Box<dyn std::error::Error>> {
        Ok(match args.get(i) {
            Some(v) => Some(v.parse()?),
            None => None,
        })
    };
    let domain = arg(2)?.unwrap_or(0) as u32;
    let count = arg(3)?;
    let matching = role.starts_with("match-");
    let bound = arg(if matching { 4 } else { 5 })?.unwrap_or(256) as u32;
    let mut config = ParticipantConfig::new(domain);
    config.user_data = ENCLAVE.to_vec();
    let participant = DomainParticipant::with_config(config)?;
    let ty = string_type(bound)?;
    let data = ty
        .get_member_by_name("data")
        .ok_or("no member data")?
        .get_id();
    let topic = participant.create_dynamic_topic(TOPIC, &ty)?;
    match role {
        "match-writer" | "match-reader" => {
            let timeout = Duration::from_secs(arg(3)?.unwrap_or(30));
            let deadline = Instant::now() + timeout;
            let matched = if role == "match-writer" {
                let writer = participant.create_publisher()?.create_datawriter_with_qos(
                    &topic,
                    DataWriterQos {
                        reliability: Reliability::reliable(),
                        history: History::KeepLast(DEPTH),
                        ..DataWriterQos::default()
                    },
                )?;
                writer.wait_for_subscriptions(1, timeout)
            } else {
                let reader = participant
                    .create_subscriber()?
                    .create_datareader_with_qos(
                        &topic,
                        DataReaderQos {
                            reliability: Reliability::reliable(),
                            history: History::KeepLast(DEPTH),
                            ..DataReaderQos::default()
                        },
                    )?;
                reader.wait_for_publications(1, timeout)
            };
            // The TypeObjects may be counted just after the match.
            while participant.learnt_types() == 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            let learnt = participant.learnt_types();
            println!("rustorb-dds: matched {matched}, {learnt} TypeObjects came by TypeLookup");
            if !matched || (bound != 0 && learnt == 0) {
                return Err("rustorb-dds: no match through TypeLookup".into());
            }
            return Ok(());
        }
        "talker" => {
            let interval = Duration::from_millis(arg(4)?.unwrap_or(1000));
            let writer = participant.create_publisher()?.create_datawriter_with_qos(
                &topic,
                DataWriterQos {
                    reliability: Reliability::reliable(),
                    history: History::KeepLast(DEPTH),
                    ..DataWriterQos::default()
                },
            )?;
            while !writer.wait_for_subscriptions(1, Duration::from_secs(1)) {}
            std::thread::sleep(Duration::from_millis(500));
            let mut i = 0u64;
            while count.is_none_or(|c| i < c) {
                i += 1;
                let text = format!("Hello World: {i}");
                println!("rustorb-dds: Publishing: '{text}'");
                let mut sample = DynamicDataFactory::create_data(&ty);
                sample.set_string_value(data, &text)?;
                writer.write(&sample)?;
                std::thread::sleep(interval);
            }
            writer.wait_for_acknowledgments(Duration::from_secs(10))?;
        }
        "listener" => {
            let deadline = Instant::now() + Duration::from_secs(arg(4)?.unwrap_or(60));
            let reader = participant
                .create_subscriber()?
                .create_datareader_with_qos(
                    &topic,
                    DataReaderQos {
                        reliability: Reliability::reliable(),
                        history: History::KeepLast(DEPTH),
                        ..DataReaderQos::default()
                    },
                )?;
            let mut got = 0u64;
            while count.is_none_or(|c| got < c) {
                if Instant::now() > deadline {
                    println!(
                        "rustorb-dds: {} TypeObjects came by TypeLookup",
                        participant.learnt_types()
                    );
                    return Err(format!("rustorb-dds: heard {got} messages").into());
                }
                let samples: Vec<DynamicData> =
                    reader.take().into_iter().filter_map(|s| s.data).collect();
                if samples.is_empty() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                for s in samples {
                    got += 1;
                    println!("rustorb-dds: I heard: [{}]", s.get_string_value(data)?);
                }
            }
        }
        _ => return Err(format!("unknown role {role}").into()),
    }
    println!(
        "rustorb-dds: {} TypeObjects came by TypeLookup",
        participant.learnt_types()
    );
    Ok(())
}
