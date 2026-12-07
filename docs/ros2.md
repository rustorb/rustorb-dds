# ROS 2 の層（rustorb-dds-ros2）

DDS の上で ROS 2（Jazzy）の決まりに従うためのクレート。ROS 2 のノードから「ROS 2 のノード」に見え、型をビルド時に知らなくても ROS 2 のメッセージを読み書きできるようにする。juiz の ROS 2 ブローカー（OpenJUIZ/juiz#664 の Step 1、追跡 issue OpenJUIZ/juiz#666、仕様 juiz の docs/spec/ros2-broker.md §13）のために作った。ROS 2 一般の部分だけを持ち、juiz のことは知らない。

ROS 2 は外から見る（black box）。ROS 2 の道具（`ros2 node list`、`ros2 topic info -v` など）とキャプチャで見えたこと、REP-2011 などの文書に書かれた決まりに従う。ROS 2 のコードは使わず、ROS 2 を入れなくてもビルド・実行できる。`.msg` ファイルはインストールされた場所から読む。

## できること

| 仕様 §13 の項目 | このクレート |
|---|---|
| 1. 名前の付け方と検査 | `names`: `topic_to_dds`（`/chatter` → `rt/chatter`）、`service_to_dds`（`rq/<name>Request`・`rr/<name>Reply`）、`TypeName::dds_name`（`pkg::msg::dds_::Name_`、service は `pkg::srv::dds_::Name_Request_`）と逆向き、`expand_topic_name`（相対名・`~`）、topic・ノード・ネームスペース・パッケージ・型の名前の検査 |
| 2. .msg/.srv から型の記述と DynamicType | `msg`（構文解析）と `TypeLibrary`（探し先・解決・DynamicType） |
| 3. RIHS01 の型ハッシュと USER_DATA | `type_description`、`MessageType::type_hash`、`UserData` |
| 4. ros_discovery_info でのノード告知 | `RosParticipant`・`Node` |
| 5. QoS のプロファイル名 | `QosProfile::from_name` |
| 6. 受け取った標本の書き手 | `RosParticipant::writer_of`、rustorb-dds の `DomainParticipant::discovered_endpoint` |
| 7. DynamicData と名前付きの値の木 | `Value`、`MessageType::to_data`・`from_data` |
| 8. 型記述サービスの client（REP-2016） | まだ（Step 6 で） |
| 9. Jazzy の Fast DDS・Cyclone DDS との試験 | interop/ros2.sh（下の「試験」） |

`.idl` ファイルはまだ読まない（ROS 2 のパッケージは `.msg` から作った `.idl` も入れるが、`.msg` があればそちらを読む）。action も扱わない。

## 型

```rust
let types = TypeLibrary::with_dirs(["my_msgs_dir"]); // その後に AMENT_PREFIX_PATH
let twist = types.message("geometry_msgs/msg/Twist")?;
twist.dynamic_type();   // geometry_msgs::msg::dds_::Twist_ の DynamicType
twist.type_hash();      // RIHS01_...
let add = types.service("example_interfaces/srv/AddTwoInts")?;
add.request();          // example_interfaces/srv/AddTwoInts_Request（rq/ の型）
```

- 型 `pkg/msg/Name` は、探し先のディレクトリを順に見て最初にある `<dir>/<pkg>/msg/Name.msg`（または `<dir>/share/<pkg>/msg/Name.msg`）。`add_ament_prefix_path` は `AMENT_PREFIX_PATH` の各 `<prefix>/share` を足す。ファイルが無ければ `add_text` で渡した文字列、それも無ければ組み込みの定義（`builtin_interfaces/msg/Time`、`service_msgs/msg/ServiceEventInfo`、`rmw_dds_common/msg/Gid`・`NodeEntitiesInfo`・`ParticipantEntitiesInfo`。service の型ハッシュとノードの告知に要るもの）。
- `part("pkg/srv/Name_Request")`・`part("pkg/action/Name_SendGoal_Request")` は、service や action の部分の型を、`add_text` でその名前のメッセージとして渡した定義から作る（部分をすでに分けて持っている層、rmw の層のため）。そうして渡した部分は、他の部分のフィールドの型にもなれる（`SendGoal_Request` の `pkg/action/Name_Goal goal`）。ファイルから読む `.msg` のフィールドはメッセージだけ。
- 作った型は覚えておき、同じ名前は 1 度だけ読む。自分を使う型（輪）はエラー。
- `.msg` の書き方は ROS 2 の文書どおり: `型 名前 [既定値]`、定数は `型 名前=値`（名前は大文字）、`T[N]`・`T[]`・`T[<=N]`、`string<=N`、同じパッケージの型は名前だけ、裸の `Header` は `std_msgs/Header`。既定値の範囲・配列の長さは型を作るときに確かめる。
- DDS の型: 構造体 `pkg::msg::dds_::Name_`、メンバー ID は 0 から順、`byte` は octet、`char` は uint8（ROS 2 の .msg → .idl の対応）、`T[N]` は配列、`T[]`・`T[<=N]` は sequence、`string<=N` は bound 付きの string。extensibility は appendable（XCDR1 では final と同じ並びになり、ROS 2 の rmw と通じることを examples/ros2 で確かめている）。
- フィールドの無いメッセージは、ROS 2 と同じく `uint8 structure_needs_at_least_one_member` を 1 つ持つ（DDS の型にも型の記述にも）。

## RIHS01 の型ハッシュ

REP-2011 の型の記述（`type_description_interfaces/msg/TypeDescription`）を JSON にして SHA-256 をとる。

- 記述は、その型と、使う型（直接でも間接でも）を名前の順に並べたもの。各型は名前とフィールド、フィールドは名前と型（型 ID、配列の長さか sequence の bound、string の bound、入れ子の型の名前）。既定値は入れない。
- 型 ID は `FieldType` の定数（`int8` 2 … `string` 17、`BOUNDED_STRING` 21、入れ子 1）、配列は +48、bound 付き sequence は +96、sequence は +144。
- JSON は 1 行、`", "` と `": "` で区切り、ASCII 以外は `\uXXXX`。キーの順は `type_description`・`referenced_type_descriptions`、`type_name`・`fields`、`name`・`type`、`type_id`・`capacity`・`string_capacity`・`nested_type_name`。
- service `pkg/srv/Name` のハッシュは、フィールド `request_message`・`response_message`・`event_message` を持つ型 `pkg/srv/Name` の記述から。`Name_Event` は `service_msgs/msg/ServiceEventInfo info`、`Name_Request[<=1] request`、`Name_Response[<=1] response`。ROS 2 は `rq/`・`rr/` の writer・reader には要求・応答それぞれの型のハッシュを載せる（examples/ros2_service）。

`std_msgs/msg/String` と `example_interfaces/srv/AddTwoInts` の要求・応答のハッシュ（ROS 2 Jazzy が載せる値）を単体テストで確かめている。ほかの型は interop/ros2.sh が、ROS 2 が各インターフェースの隣に入れる `.json` のハッシュと全部比べる。

`UserData` は USER_DATA の `key=value;` の並び。`typehash=RIHS01_...;` のほかに別の項目（juiz の `juiz=<uuid>;` など）を並べて載せられ、受け取った側でも引ける。

## ノード

```rust
let ros = RosParticipant::new(domain_id)?;       // USER_DATA に enclave=/;
let node = ros.create_node("/", "talker")?;      // ros_discovery_info に告知
let p = node.create_publisher("chatter", &string, &QosProfile::DEFAULT, &UserData::new())?;
p.publish(&Value::Struct(vec![("data".into(), Value::String("hi".into()))]))?;
let s = node.create_subscription("chatter", &string, &QosProfile::SENSOR_DATA, &UserData::new())?;
for (value, info) in s.take()? {
    let writer = ros.writer_of(&info);           // 書き手の GUID・participant・USER_DATA
}
```

- `ros_discovery_info`（型 `rmw_dds_common/msg/ParticipantEntitiesInfo`）に、participant の GID と、各ノードのネームスペース・名前・reader と writer の GID を書く。GID は DDS の GUID の 16 octet。ノードやその reader・writer を作るたび、drop するたびに全体を書き直す。writer は RELIABLE・TRANSIENT_LOCAL・KEEP_LAST(1) で、後から来た相手も最新を受け取る。これが無いと ROS 2 は `ros2 node list` にノードを出さず、`ros2 topic info -v` で `_NODE_NAME_UNKNOWN_` と出す（通信はできる）。
- writer・reader の USER_DATA は `typehash=...;` と、渡した `UserData` の項目。
- `RosParticipant` の writer・reader は TypeInformation を載せない（`ParticipantConfig::type_information` を切る）。ROS 2 は型の名前で照合する。Fast DDS 3（Kilted 以降の rmw_fastrtps）は、相手の TypeInformation を自分の型に解決できないとマッチしない（#159）。
- `Node::create_writer`・`create_reader` は任意の DDS topic（service の `rq/`・`rr/` など）の writer・reader をノードのものとして作る。service 自体（要求と応答の対応）は rustorb-dds の `rpc` を使う。
- `writer_of` は SEDP で知った相手の writer を返す。同じ participant の writer の標本と、もう居なくなった writer では `None`。

## グラフ

```rust
let graph = ros.graph()?;                     // 今のグラフ
graph.node_names();                           // (名前, ネームスペース)
graph.topic_names_and_types();                // /chatter → {std_msgs/msg/String}
graph.service_names_and_types();              // /add_two_ints → {example_interfaces/srv/AddTwoInts}
graph.publishers("/chatter");                 // GID、ノード、QoS、USER_DATA
graph.publisher_names_and_types_by_node("/", "talker");
let changed = ros.graph_condition();          // グラフが変わったかもしれないとき true になる GuardCondition
```

- `graph` は、SEDP で知った他の participant の writer・reader、他の participant が `ros_discovery_info` に書いたノードと endpoint の対応、自分のノードと endpoint を合わせたもの（`Graph`、`GraphNode`、`GraphEndpoint`）。`ros_discovery_info` は RELIABLE・TRANSIENT_LOCAL・KEEP_ALL の reader で読み、居なくなった participant の分は捨てる。
- ノードの分からない endpoint（ROS 2 でない DDS のプログラム、または告知がまだ届いていない）は `node` が `None`。
- `GraphEndpoint::qos`（`EndpointQos`）は RELIABILITY・DURABILITY・DEADLINE・LIFESPAN・LIVELINESS。他の participant の endpoint は SEDP が告げた値で、HISTORY は SEDP に無いので `GraphHistory::Unknown`。自分の endpoint は作ったときの QoS（HISTORY も）。`Node::register_endpoint` には `EndpointQos` を渡す（`EndpointQos::from(&QosProfile)` でも作れる）。
- `GraphNode::enclave` は、そのノードの participant が USER_DATA に載せた `enclave=...;`（rustorb-dds の `DomainParticipant::discovered_participant_user_data`）。載せていなければ空。
- service は要求の topic で数える：`rq/` の reader が server、writer が client。型は `pkg/srv/Name`（`_Request`・`_Response` を外す）。
- `graph_condition` は、他の participant の endpoint が見つかった・変わった・消えたとき（rustorb-dds の `DomainParticipant::set_discovery_condition`）、`ros_discovery_info` に何か届いたとき、自分のノードや endpoint が変わったときに true になる。読む側が false に戻す。
- `Node::register_endpoint` は、別の方法で作った writer・reader（`create_raw_topic` のものなど）をノードのものとして告知し、グラフに入れる。rmw の層（rustorb/rustorb-dds#157）のため。

## QoS のプロファイル

| 名前 | reliability | durability | history |
|---|---|---|---|
| `default`、`services_default` | RELIABLE | VOLATILE | KEEP_LAST(10) |
| `sensor_data` | BEST_EFFORT | VOLATILE | KEEP_LAST(5) |
| `parameters`、`parameter_events` | RELIABLE | VOLATILE | KEEP_LAST(1000) |
| `system_default` | RELIABLE | VOLATILE | KEEP_LAST(1)（DDS の既定） |
| `rosout` | RELIABLE | TRANSIENT_LOCAL | KEEP_LAST(1000)（ROS 2 の lifespan 10 s は付けない） |
| `clock` | BEST_EFFORT | VOLATILE | KEEP_LAST(1) |
| `transient_local` | RELIABLE | TRANSIENT_LOCAL | KEEP_LAST(1)（`/tf_static`・`/map` など） |

`best_available` は相手に合わせて決まるので扱わない。`with_depth` で深さを変えられる。

## 値

`Value` は Bool・Int（符号付き）・UInt（符号無し、`char`・`byte` も）・Float・String・Bytes（`byte`・`uint8`・`char` の配列と sequence）・List・Struct（名前とフィールドの値の並び）。

- `MessageType::to_data(&Value)` は型と照らして DynamicData を作る。整数の範囲外、float32 に収まらない数、bound を超える string、長さの違う配列、bound を超える sequence、メッセージに無いフィールド、種類の違う値はエラー（`Error::Value`、どのフィールドかを `points[1].x` の形で示す）。省いたフィールドは既定値（.msg の既定値、無ければ 0・空）。
- `from_data` は DynamicData を `Value` に戻す。`default_value` は既定値だけの値。

## 試験

- 単体テストと `tests/`（.msg の解析、型の記述、値の往復と検査、2 つの participant の間の送受信、書き手の USER_DATA、`ros_discovery_info` の中身）。
- interop/ros2.sh（CI の `ros2` ジョブ、ROS 2 Jazzy、rmw_fastrtps_cpp と rmw_cyclonedds_cpp）:
  - `typehashes`: `ros2_typehash` が `AMENT_PREFIX_PATH` の全 `.msg`・`.srv` と組み込みの定義のハッシュを計算し、`ros2_typehash.py` が ROS 2 の入れた `.json` のハッシュと比べる。
  - `rustorb-node-to-<rmw>`: `ros2_node talker`（ノード `/rustorb_talker`）を `ros2 node list`・`ros2 topic info -v /chatter`（ノード名と型ハッシュ）・`ros2 topic echo --once /cmd_vel geometry_msgs/msg/Twist` で見る。
  - `<rmw>-to-rustorb-node`: demo の talker と `ros2 topic pub /cmd_vel` を `ros2_node listener`・`twist_listener` が受け、writer の USER_DATA に型ハッシュがあることを確かめる。

## 後回しにしたもの

- 型記述サービス（REP-2016、`type_description_interfaces/srv/GetTypeDescription`）の client。juiz の Step 6（OpenJUIZ/juiz#671）で。
- `.idl` ファイル、action、ROS 2 の名前の置き換え（`{node}` など）と remap。
