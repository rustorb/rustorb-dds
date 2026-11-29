# rustorb-dds

Rust 製の DDS（Data Distribution Service）実装です。[rustorb](https://github.com/rustorb/rustorb) プロジェクトの一部です（[English](README.md)）。

**現状: 初期段階です。** 参加者どうしが SPDP と SEDP で互いを見つけ、reliable または best-effort の writer と reader で UDPv4 の上でサンプルをやり取りできます。キー付きのインスタンス、データグラムに収まらない大きなサンプル（DATA_FRAG）、TRANSIENT_LOCAL・TRANSIENT・PERSISTENT の durability（[docs/durability.md](docs/durability.md)）、パーティション、LIVELINESS と DEADLINE、通信状態の WaitSet・Condition・listener、Content Filtered Topic、DDS-RPC の要求と応答にも対応しています。Cyclone DDS、Fast DDS と hello world が両方向で通ります。reliable、transient-local、liveliness でも通ります。ROS 2 のデモの talker・listener とも `std_msgs/msg/String` を両方向にやり取りでき、サービス `add_two_ints` も両方向に呼べます（[interop](interop/)）。OMG の各規格への対応状況は [docs/compliance.md](docs/compliance.md) にあります。Cyclone DDS、Fast DDS とのレイテンシ、スループット、discovery の時間の比較は [docs/benchmark.md](docs/benchmark.md)（[bench](bench/)）にあります。計画は [rustorb/rustorb#111](https://github.com/rustorb/rustorb/issues/111) にあります。

hello world は、2 つの端末で次を実行すると試せます。

```sh
cargo run --example hello_world -- sub
cargo run --example hello_world -- pub
```

Python からは（`pip install ./python`、[python/](python/README.md) を参照）:

```sh
python python/examples/hello_world.py sub
python python/examples/hello_world.py pub
```

## クレート構成

| クレート | 役割 | ライセンス |
|---|---|---|
| `rustorb-dds` | DCPS API（DDS 1.4） | MIT OR Apache-2.0 |
| `rustorb-rtps` | 通信路（DDSI-RTPS 2.5）: メッセージ、ディスカバリ、writer と reader | MIT OR Apache-2.0 |
| `rustorb-xtypes` | 型系（DDS-XTypes 1.3）: TypeObject、型の互換判定、DynamicData | MIT OR Apache-2.0 |
| `rustorb-dds-security` | DDS Security 1.2 の組み込みプラグイン（PKI-DH、Permissions、AES-GCM-GMAC）。RustCrypto を使う。`rustorb-dds` は feature `security` で使う（[docs/security.md](docs/security.md)） | MIT OR Apache-2.0 |
| `rustorb-dds-python` | Python パッケージ `rustorb_dds`（[python/](python/)）のネイティブモジュール。PyO3 を使う。crates.io には公開しない | MIT OR Apache-2.0 |
| `rustorb-dds-ffi` | C++ と Java のバインディングの土台になる C ABI（[`include/rustorb/dds.h`](crates/rustorb-dds-ffi/include/rustorb/dds.h)、[docs/c-abi.md](docs/c-abi.md)） | MIT OR Apache-2.0 |
| `rustorb-dds-corba` | CORBA の TypeCode と any（`rustorb-core`）を DDS-XTypes の型と DynamicData に変換し、その逆も行う（[docs/corba.md](docs/corba.md)）。ORB に依存するのはこのクレートだけ | MIT OR Apache-2.0 |
| `rustorb-dds-ros2` | DDS の上の ROS 2 の決まり: 名前（`rt/`、`rq/`、`rr/`、`pkg::msg::dds_::Name_`）、`.msg`/`.srv` からの DynamicType、RIHS01 の型ハッシュ、QoS プロファイル、`ros_discovery_info` でのノードの告知、名前付きの値の木（[docs/ros2.md](docs/ros2.md)） | MIT OR Apache-2.0 |

C++ バインディング（[cpp/](cpp/)、[docs/cpp.md](docs/cpp.md)）はヘッダだけで、この C ABI の上に ISO/IEC の C++ PSM（`<dds/dds.hpp>`）を実装します。型は `rustorb-idl -bc++11 -Wbdds_only` が書きます（MIT OR Apache-2.0）。

Java バインディング（[java/](java/)、[docs/java.md](docs/java.md)）は、この C ABI の上に FFM API（Java 22 以降）で Java 5 PSM for DDS（`org.omg.dds`）を実装します。型は `rustorb-idl -bjava -Wbdds_only` が書きます（MIT OR Apache-2.0）。

OpenRTM-aist 2.0 のデータポートを Fast DDS の転送でつなぐと、同じ型と QoS の rustorb-dds の writer、reader と通じます（[docs/openrtm.md](docs/openrtm.md)）。

XCDR1/XCDR2 の符号化は `rustorb-cdr` に、DDS の型サポートの trait は `rustorb-typesupport` にあります。どちらも rustorb リポジトリにあり、ORB と共有しています。IDL の生成器は [rustorb-idl](https://github.com/rustorb/rustorb-idl) です。DDS のクレートが依存するのは `rustorb-cdr` と `rustorb-typesupport` だけです（`rustorb-dds-corba` だけが ORB の `rustorb-core` にも依存します）。生成器は GPL-3.0-or-later ですが、生成されたコードはこのライセンスの対象外です。

## 段階

1. **D0**（rustorb 側）: `rustorb-cdr` の XCDR1/XCDR2、`rustorb-idl` による DDS の型サポートの出力
2. **D1**: RTPS メッセージ、SPDP/SEDP、best-effort の writer/reader。Cyclone DDS・Fast DDS と hello world を双方向で通す
3. **D2**: reliable、DATA_FRAG、キー付きインスタンス、History/Durability/Liveliness/Deadline、WaitSet。ROS 2 の talker/listener と接続
4. **D3**: TypeObject、型の互換判定、TypeLookup、DynamicData、Python バインディング
5. **D4**: C++/Java、OpenRTM-aist 2.0、TypeCode ⇄ TypeObject の橋渡し
6. **D5**（進行中、#55）: Content Filtered Topic、DDS-RPC、共有メモリ、DDS Security

## clean-room

OMG の仕様（DDS 1.4、DDSI-RTPS 2.5、DDS-XTypes 1.3、DDS Security、IDL4）と、他実装との黒箱の相互接続試験だけを根拠に実装します。他の DDS 実装のソースコードは読まず、写しません。詳しくは [CONTRIBUTING.md](CONTRIBUTING.md) を見てください。

## ライセンス

MIT OR Apache-2.0 のどちらかを選べます（[LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE)）。
