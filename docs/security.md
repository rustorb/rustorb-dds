# DDS Security

rustorb/rustorb#111 の D5（#55）の 4 番目、#59 をまとめる。OMG DDS Security 1.2（formal/25-03-06、wire は 1.1 と同じ）の組み込みプラグイン 3 つを、仕様から書いた。

- 認証 DDS:Auth:PKI-DH: X.509 証明書（EC P-256 または RSA 2048）と、DH（MODP-2048-256）または ECDH（P-256）の handshake。DH の SharedSecret は、合意した数を先頭の 0 octet を除いた big-endian で SHA-256 にかける（Fast DDS 2.11 と同じ。p の長さに 0 を詰めると 256 回に 1 回鍵が食い違った、#167）。
- アクセス制御 DDS:Access:Permissions: permissions CA が S/MIME で署名した governance と permissions の XML 文書。
- 暗号 DDS:Crypto:AES-GCM-GMAC: AES-256-GCM（暗号化）と AES-256-GMAC（署名）。RTPS メッセージ、submessage、payload の各段で、governance の指定どおりに守る。

暗号には RustCrypto の crate（aes-gcm、sha2、hmac、p256、rsa、x509-cert、cms、x509-ocsp など）を、XML には roxmltree を使う。どれも MIT/Apache-2.0（`subtle` だけ BSD-3-Clause、RustCrypto が使う）。

## 使い方

`rustorb-dds` の feature `security`（既定では無効）で、`ParticipantConfig::security` に `SecurityConfig` を入れる。値は URI で、`file:` か `data:,`（後ろに文書そのもの）。

```rust
use rustorb_dds::{DomainParticipant, ParticipantConfig, SecurityConfig};

let mut config = ParticipantConfig::new(0);
config.security = Some(SecurityConfig {
    identity_ca: "file:/etc/dds/identity_ca.pem".into(),
    identity_certificate: "file:/etc/dds/cert.pem".into(),
    private_key: "file:/etc/dds/key.pem".into(),
    permissions_ca: "file:/etc/dds/permissions_ca.pem".into(),
    governance: "file:/etc/dds/governance.p7s".into(),
    permissions: "file:/etc/dds/permissions.p7s".into(),
    password: None,
    crl: None,
    logging: None,
});
let participant = DomainParticipant::with_config(config)?;
```

仕様の property 名（`dds.sec.auth.identity_ca` など）の組からは `SecurityConfig::from_properties`、または `ParticipantConfig::set_properties`（DomainParticipantQos の PROPERTY、7.2.5。`dds.sec.` で始まらない名前は無視し、6 つのうち欠けたものがあれば `Error::Security`。`rustorb.dds.sec.` で始まる名前も取る）。例 `hello_world` は、環境変数 `RUSTORB_DDS_SECURITY` で名前を指したファイル（1 行に `名前=値`）から読む。`RUSTORB_DDS_SECURITY_LOG=1` で、handshake の失敗などと、handshake と鍵交換の各段階（時刻つき）、まだ準備ができていない相手の状態（5 秒ごと）を stderr に出す。

### 暗号化された秘密鍵と CRL

#73 で足した。どちらも省ける。

- `dds.sec.auth.password`（`SecurityConfig::password`）: 暗号化された秘密鍵のパスワード。読める形は次のとおり。
  - PKCS #8 の `ENCRYPTED PRIVATE KEY`（PBES2。`openssl pkcs8 -topk8 -v2 aes-256-cbc` が書くもの）。
  - `Proc-Type: 4,ENCRYPTED` と `DEK-Info`（RFC 1421）の付いた `EC PRIVATE KEY`、`RSA PRIVATE KEY`、`PRIVATE KEY`。暗号は AES-128/192/256-CBC で、`openssl ec -aes256` などが書くもの。
- パスワードの扱い:
  - パスワードはパスフレーズとして使う。Cyclone DDS 0.10.4 で確かめたとおり、`openssl` で暗号化した鍵はそのまま読める。
  - 表 50 は「AES-128 の鍵そのものの Base64 で、AES128-CBC で復号する」と書く。そこで `DEK-Info` が AES-128-CBC のときは、パスフレーズとして復号できなければ、その読み方も試す。
  - property がなければ、`file:` の URI の問い合わせ部分の `password=`（表 50 の例 `file:key.pem?password=OpenSesame`）を使う。
- `rustorb.dds.sec.auth.crl`（`SecurityConfig::crl`）: identity CA の CRL（PEM の `X509 CRL` をいくつでも、または DER）の URI。この property は仕様に名前がないので、rustorb-dds 独自の名前にした（Cyclone DDS は `org.eclipse.cyclonedds.sec.auth.crl`）。
  - CRL は identity CA の署名があり、`thisUpdate` を過ぎていて、`nextUpdate` を過ぎていないものに限る。どれかを欠けば参加者を作れない。
  - 自分の証明書が失効していれば参加者を作れない（validate_local_identity）。handshake の相手の証明書が失効していれば、認証しない（validate_remote_identity、10.3.3）。
  - CRL は参加者を作るときに一度だけ読む。

### OCSP

#73 で足した（RFC 6960。10.3.2.5、10.3.3）。property の名前は仕様にないので rustorb-dds 独自にした。`SecurityConfig::ocsp`（`OcspOptions`）でも同じことを決められる。

- `rustorb.dds.sec.auth.ocsp`: OCSP を使う。値は responder の URL（`http://host[:port]/path`）か、`aia`（証明書の Authority Information Access の responder）。`https:` は使えない。
- `rustorb.dds.sec.auth.ocsp_timeout`: 問い合わせの timeout の秒数（既定は 3）。
- `rustorb.dds.sec.auth.ocsp_refresh`: 状態を問い合わせなおす間隔の秒数（既定は 300。0 なら認証のときだけ）。

ふるまい:

- 参加者を作るとき、自分の証明書の状態を responder に問い合わせる。good でなければ（revoked、unknown、responder に届かない）、参加者を作れない。good の応答は handshake の request と reply に `ocsp_status` として付ける（stapling）。
- 相手が `ocsp_status` を付けてきたら、OCSP を使わない設定でも確かめる。identity CA（か、CA が `id-kp-OCSPSigning` で委ねた responder）の署名があり、その証明書についての有効な応答で、good なら問い合わせずに認める。revoked なら認証しない。それ以外は付いていないものとして扱う。
- OCSP を使う設定なら、相手の証明書の状態を responder に問い合わせ、good でなければ認証しない。結果は refresh の間隔（と応答の nextUpdate）まで覚えておく。
- refresh の間隔ごとに、別の thread で自分の状態と認証の済んだ相手の状態を問い合わせなおす。revoked になった相手は `revoke_participant` と同じく失効させ、governance が許せば鍵を更新する。
- 問い合わせは HTTP/1.0 の POST で、SHA-1 の CertID、nonce なし。handshake の中の問い合わせは、そのあいだ参加者の thread を止める（timeout まで）。
- secure SPDP の `identity_status_token`（10.3.2.2）での状態の配布はしない。

### ログ（DDS:Logging:DDS_LogTopic）

#73 で足した、組み込みの logging plugin（9.6、10.6）。`SecurityConfig::logging` に `security_log::LogOptions` を入れるか、次の PROPERTY で設定する。名前は `dds.sec.<plugin>.builtin.<plugin 名>.` の形にした（仕様は名前を決めていない）。

- `dds.sec.log.builtin.DDS_LogTopic.logging_level`: この重さ以上を記録する。10.6 の `LoggingLevel` の名前（`ERROR_LEVEL`、`ERROR` でもよく、大文字小文字は問わない）か、番号（0 が EMERGENCY、7 が DEBUG）。既定は `ERROR_LEVEL`。
- `dds.sec.log.builtin.DDS_LogTopic.log_file`: 追記するファイル。
- `dds.sec.log.builtin.DDS_LogTopic.distribute`: `true` なら、トピック `DDS:Security:LogTopicV2`（型 `BuiltinLoggingTypeV2`、`rustorb_dds::security_log`）に publish する。

どれか一つでもあればログが有効になる。オプションは参加者を作るときに決まり、後から変えられない（9.6.2.1）。

- 記録する出来事と重さ:
  - 自分の証明書や permissions の検証の失敗（CRITICAL）。参加者を作れなかったときで、ファイルにだけ書く。
  - 参加者として domain に入ったこと（INFORMATIONAL）。
  - handshake の失敗（ERROR）と成功（INFORMATIONAL）。
  - 相手の permissions が domain に入ることを許さない（ERROR）。
  - 自分の writer・reader が permissions で拒まれた（ERROR）。
  - 相手の writer・reader が permissions で拒まれた（WARNING）。
- `structured_data` の `"DDS"` には `guid`、`domain_id`、`plugin_class`、`plugin_method` を入れる（表 47）。`msgid` は `<plugin_class>.<plugin_method>`、`facility` は 10。`hostname`（`HOSTNAME` か /etc/hostname）、`appname`（実行ファイル名）、`procid`（プロセス ID）も入れ、`hostip` は空にする。
- ファイルには 1 行に 1 件、`<RFC 3339 の UTC 時刻> <重さ> <plugin_class>.<plugin_method> guid=<GUID> domain_id=<id>: <本文>` の形で書く。
- トピックには 10.6 の組み込みの規則を、governance より先に当てる。
  - 書くのは domain に入れる参加者なら誰でもよい。
  - 読むには permissions の subscribe の grant が要る。
  - data は ENCRYPT、metadata は SIGN、discovery は守らない。
  - 1.1 までの名前 `DDS:Security:LogTopic` にも同じ規則を当てるが、publish するのは V2 だけ。
- writer は RELIABLE、KEEP_LAST 64 の VOLATILE。reader が match する前のメッセージは届かない。
- 型の `structured_data` は仕様では `map<string, NameValuePairSeq>`。rustorb-idl に map がないので、Rust の型では `StructuredDataEntry`（`key` と `value`）の列にしている。直列化は同じで、XTypes の型の記述（TypeObject）は map にしてある。
- `set_listener`（LoggerListener）はない。同じ参加者で読むときも grant が要る。
- `RUSTORB_DDS_SECURITY_LOG=1` は今までどおり、同じ出来事を stderr に出す。

### data tagging（DDS:Tagging:DDS_Discovery）

#73 で足した（9.7）。`DataWriterQos::data_tags` と `DataReaderQos::data_tags` に (name, value) の組を入れる。

- タグは writer・reader の SEDP に `PID_DATA_TAGS`（0x1003）で載せ、受け取った相手の分も読む。DataWriter tagging なので、サンプルごとには送らない。
- permissions の `<publish>`・`<subscribe>` の `<data_tags>` を見る（10.4.1.5.3.4.1.5、10.4.1.5.3.4.2.5）。
  - allow rule: entity のタグがどれも `<data_tags>` にあれば当てはまる。`<data_tags>` がなければ、タグのない entity だけが当てはまる。
  - deny rule: entity のタグのどれかが `<data_tags>` にあれば当てはまる。`<data_tags>` がなければ、タグによらず当てはまる。
- 自分の writer・reader は、作るときに確かめる（check_create_datawriter・datareader）。相手の writer・reader は、match するときに、相手の permissions とタグで確かめる。
- writer と reader のタグどうしは比べない（仕様にない）。タグは今は Rust の QoS にだけあり、他の言語の QoS にはない。

### 失効と鍵の更新（key revision）

#73 で足した（9.3.2.12.2、9.5.1.6、9.8.9.5、10.5.3.2）。

- `DomainParticipant::revoke_participant(prefix)` は、認証の済んだ相手の identity を失効させる（on_revoke_identity）。その相手とのやりとりをやめ（discovery から外す）、その証明書は二度と認証しない。governance の `<enable_key_revision>true</enable_key_revision>` のとき、続けて鍵を更新する。`<enable_key_revision>` のない（1.1 の）governance では偽とみなす。
- `DomainParticipant::revise_keys()` は鍵を更新する（revise_local_entity_keys）。参加者の鍵（RTPS protection）と、writer・reader の submessage と payload の鍵の、新しい revision を作る。transformation_kind の先頭 3 octet の revision を 1 つ進め、master_salt と master_sender_key は新しくし、sender_key_id と receiver-specific key はそのままにする。volatile message の鍵（相手ごとの KxKey）は更新しない。
- 新しい revision は、認証の済んだ match している相手に volatile message で送る。相手がみな ack するか、2 秒たったら使い始める（activate_key_revision）。それより前に失効した相手には送らないので、使い始めたあとのものは読めない。
- 受け取る側は、同じ sender_key_id の鍵を revision として足し、最後の 8 個を持つ。writer は、あとで match した reader に、今の鍵に加えて 7 個前までの payload の鍵も送る（history に残るサンプルは、書いたときの鍵で暗号化してあるため）。8 個以上前の鍵で書いたサンプルは、あとで match した reader には読めない。
- 他の実装（Cyclone DDS 0.10.4、Fast DDS 2.11）は revision を作らないので、相互接続では revision 0 のままで、これまでと変わらない。

### 事前共有鍵（PSK）

#84 で足した（DDS Security 1.2 の 9.4.2.4、10.4.1.2.5.8、10.5.1.2〜10.5.1.4、10.5.2.1.3、10.7〜10.9）。認証の前のメッセージ（SPDP、handshake、鍵の交換など、7.5.7 の bootstrapping message）も含めて、RTPS メッセージ全体を、同じパスフレーズを持つ参加者どうしだけが読めるようにする。`ParticipantConfig::psk`（`PskConfig`）か、次の PROPERTY で設定する。

- `dds.sec.crypto.rtps_psk_secret_passphrase`: `<passphrase_id>:<passphrase>` の URI（`data:,` か `data:`、または `file:`）。例 `data:,5612:Open Sesame`。id は 2^32 未満の 10 進数で、下位 8 bit が 0xFF のものは使えない。パスフレーズは 1〜512 文字の印字できる ASCII で、空白で始まったり終わったりしない。表 76 の名前 `dds.sec.crypto.psk.secret_passphrase` も読む。
- `dds.sec.crypto.rtps_psk_secret_passphrase_extra`（10.9.1 の名前 `..._alt` も読む）: 受け取るときにも使うパスフレーズの URI（1 行に 1 つ）。パスフレーズを動かしたまま入れ替えるためのもの。
- `dds.sec.crypto.rtps_psk_symmetric_cipher_algorithm`: `AUTO`（既定。AES256-GCM）、`AES256-GCM`、`AES128-GCM`。なければ `dds.sec.crypto.symmetric_cipher_algorithm` を使う（10.5.1.1）。
- `dds.sec.access.rtps_psk_protection_kind`: `NONE`、`SIGN`、`ENCRYPT`（既定）。PSK のプラグインを使うときだけ見る（下）。

使い方は 2 つある。

- PSK のプラグイン（DDS:Auth:PSK、DDS:Access:PSK、DDS:Crypto:PSK）: `security`（証明書など 6 つ）を与えず、`psk` だけを与える。PROPERTY なら上の property だけを入れる。認証もアクセス制御もしない（相手はみな unauthenticated で、何でも許す）が、すべての RTPS メッセージをパスフレーズの鍵で守るので、パスフレーズを知らない参加者とは discovery から先に進まない。SPDP では identity token `DDS:Auth:PSK:1.2`、permissions token `DDS:Access:PSK:1.2` と、`is_rtps_psk_protected`（と ENCRYPT なら `is_rtps_psk_encrypted`）の bit を立てた security info を告知する（10.8.3）。
- 組み込みのプラグイン（PKI-DH など）と一緒に: governance の domain rule の `<rtps_psk_protection_kind>`（`NONE`、`SIGN`、`ENCRYPT`、なければ NONE）が SIGN か ENCRYPT なら、`psk` が要る（なければ参加者を作れない）。participant の鍵（`rtps_protection_kind`）で守らないメッセージ、つまり bootstrapping message と、`rtps_protection_kind` が NONE のときのすべてのメッセージを、パスフレーズの鍵で守る（9.4.2.4 の `is_rtps_psk_protected`）。

ふるまい:

- 鍵は 10.5.2.1.3 のとおり、パスフレーズと、domain id と domain tag（rustorb-dds では空）の SHA-256、メッセージの RTPS header（protocol version、vendor id、GUID prefix）から HMAC-SHA256 で導く。仕様の例（passphrase_id 5632、domain 201）と同じ値になることを試験で確かめている。sender_key_id は domain の hash の 3 octet と passphrase_id の下位 8 bit、key revision は passphrase_id の上位 24 bit。
- 送るメッセージは SRTPS_PREFIX に A（header を AAD にする）と P（PSK）の flag を立てて守る。ENCRYPT は AES-GCM、SIGN は AES-GMAC。受け取ったメッセージは、P の flag があれば key id と revision からパスフレーズを選び、送り手の header から導いた鍵で確かめる。変換の種類（GCM か GMAC か、鍵の長さ）が自分のものと違うもの、A の flag のないもの、どちらの鍵でも守られていないものは捨てる。
- PSK を使う参加者は、shared memory でもサンプルを参照で渡さない（メッセージを守るため）。
- 試験の相手が見つかっていない。Cyclone DDS 0.10.4 と Fast DDS 2.11 は 1.1 の実装で PSK がない。HeaderExtension は送らないので、受け取ったメッセージに HeaderExtension があると、守られていないものとして捨てる。

### ほかの言語から

どれも DomainParticipantQos の PROPERTY に、上の 6 つの `dds.sec.*`（と、要れば `dds.sec.auth.password`、`rustorb.dds.sec.auth.crl`、`rustorb.dds.sec.auth.ocsp*`、`dds.sec.log.builtin.DDS_LogTopic.*`、PSK の property）を入れる。PSK のプラグインだけなら、PSK の property だけを入れる。ログのトピックの型は今は Rust にだけある。C ABI、C++、Java のライブラリは feature `security` 付きで作る。

- C ABI: `rdds_participant_qos` の `property`（`rdds_property` の配列）と `property_len`。
- C++: `dds::core::policy::Property`（`set(name, value)`）を `DomainParticipantQos` に入れる。
- Java: `PolicyFactory.Property().with(name, value)` を `DomainParticipantQos` に入れる。
- Python: `DomainParticipant(domain_id, properties={...})`（dict か組の列）。

C++ と Python の例 `hello_world` も `RUSTORB_DDS_SECURITY` を読む。

## しくみ

- 参加者の GUID prefix は証明書の subject 名と候補の GUID から作る（10.3.3）。
- SPDP で identity token、permissions token、`PID_PARTICIPANT_SECURITY_INFO` を告知する。identity token を告知する相手とは、stateless message の endpoint（best-effort）で handshake をし、通るまでその相手との discovery を進めない。governance が `allow_unauthenticated_participants` を許すときは、認証しない相手には守られていないものだけを見せる。
- handshake のあと、相手の permissions を CA で確かめて、domain に入れるか（`enable_join_access_control`）を決める。鍵は volatile message secure endpoint（reliable、KxKey で暗号化）で交わす。
- 守られた topic の writer と reader は、相手の permissions が publish か subscribe を許すときだけ match する（`enable_read_access_control`、`enable_write_access_control`）。
- `enable_discovery_protection` の topic の endpoint は secure SEDP（`DCPSPublicationsSecure` など）で、`enable_liveliness_protection` なら secure WLP で告知する。これらの endpoint にも鍵がある（9.8.9.3）。
- `enable_discovery_protection` のとき、認証の済んだ相手とは secure SPDP（`DCPSParticipantsSecure`、7.5.1.6）でも参加者のデータを交わす（reliable、transient local、KEEP_LAST 1）。参加者の削除もそこで送り、相手の ack を最大 300 ms 待つ。secure SPDP でデータを受け取った相手については、平文 SPDP からはデータの変更も dispose も受け取らず、lease の更新だけに使う。
- SPDP と stateless、volatile のメッセージは bootstrap なので RTPS protection の外に置く（7.5.7）。
- DATA_FRAG で送る大きな標本の payload: Cyclone DDS 0.10 と Fast DDS 2.11 は DATA_FRAG の submessage ごとに payload を encode する（sampleSize と断片番号は守る前の標本のもの）。rustorb-dds は 0.4 まで、分ける前に標本全体を encode していた。仕様はどちらとも決めていない（DDSSEC13-50）ので、vendor id が rustorb-dds のものでない相手とは、他の実装に合わせる: その writer からの DATA_FRAG は submessage ごとに decode してから組み立て、その reader へは守る前の標本を分けて DATA_FRAG ごとに encode する。rustorb-dds どうしでは標本全体のままで、前の版とも通じる（#140）。

## 確かめたこと

- `tests/security.rs`（守られた topic の送受信、permissions による拒否、認証しない参加者の無視、secure SPDP での削除）、暗号化された秘密鍵と、CRL で失効した相手の拒否、ログのファイルとトピック（grant のある参加者だけが読める）、permissions の data tags、identity の失効と鍵の更新（あとで match した reader が古い revision のサンプルを読めること）、OCSP（この process の中の responder で、作るときの確認と、あとで revoked になった相手の失効）（#73）、C ABI・C++・Java・Python の PROPERTY からの設定の試験、`tests/psk.rs`（PSK のプラグインだけの参加者どうしの送受信と、別のパスフレーズや PSK のない参加者が discovery さえしないこと、PROPERTY からの SIGN と AES-128、`_extra` のパスフレーズでの入れ替え、governance の `rtps_psk_protection_kind` と PKI-DH の組み合わせ）（#84）と `rustorb-dds-security` の単体試験（`tests/revocation.rs`: 鍵の形式ごとの復号、誤ったパスワード、期限切れや別の CA の CRL。`tests/ocsp.rs`: 応答の署名（委ねた responder を含む）、SHA-1 と SHA-256 の CertID、HTTP の問い合わせ、stapling）。
- 守られた topic の pcap に平文の標本がなく、メッセージが SRTPS で守られていること。
- `interop/run.sh` の `-secure` の 16 ケース: Cyclone DDS 0.10.4、Fast DDS 2.11.2 と 2 方向で、best-effort（discovery、liveliness、metadata、data を暗号化）と、RTPS メッセージ全体も暗号化した reliable。Rust の例に加えて、Python（best-effort）と C++（reliable）の例が PROPERTY で設定したもの（#69）。RTPS protection SIGN も手で試して通った。#73 からは、rustorb 側の秘密鍵を暗号化し（`dds.sec.auth.password`）、別の証明書を失効させた CRL を与えている。相手ごとに合わせたことは `interop/README.md` にある。
- `interop/run.sh` の `-secure-large` と `-secure-sign-large`（#140）: data を暗号化して（rustorb 側で損失を入れて）、または署名して、300,000 octet の標本を reliable で、Cyclone DDS 0.10.4、Fast DDS 2.11.2 と 2 方向。

## 未対応

- secure SPDP の `identity_status_token`（読み飛ばすだけで、送らない）。
- PKCS #11（`pkcs11:` の URI）、`https:` の OCSP responder。
- PSK の相互接続の試験（相手がない）、HeaderExtension のあるメッセージの PSK。
- 他の言語の QoS の data tags。
- ログの LoggerListener、レガシーの `DDS:Security:LogTopic` への publish、他の言語でのログのトピックの型。
- 他の言語からの `revoke_participant`・`revise_keys`。
