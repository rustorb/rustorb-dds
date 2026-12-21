#!/usr/bin/env bash
# Runs ROS 2's demo talker and listener (demo_nodes_cpp) against the
# rustorb-dds `ros2` example, and its add_two_ints client and server
# against the `ros2_service` example, in both directions, with each ROS 2
# middleware given, on this host. Then the ROS 2 layer, rustorb-dds-ros2:
# the type hashes it computes against those ROS 2 ships, and its
# `ros2_node` example against ROS 2's tools (`ros2 node list`, `ros2 topic
# info -v`, `ros2 topic echo` and `ros2 topic pub`, which the ROS 2
# packages ros2node and ros2topic give; the cases are skipped without
# them).
#
#   interop/ros2.sh
#
# Needs a ROS 2 installation sourced (setup.bash), with demo_nodes_cpp
# and the middlewares in RMWS; see interop/README.md. ROS 2 is used as a
# black box: its programs, as distributed.
#
# Environment:
#   RMWS     the ROS 2 middlewares (RMW_IMPLEMENTATION) to run with
#            (default: rmw_fastrtps_cpp rmw_cyclonedds_cpp)
#   RUST     the rustorb-dds `ros2` example to run (default: built with
#            cargo)
#   RUST_SERVICE  the rustorb-dds `ros2_service` example to run
#            (default: built with cargo)
#   RUST_NODE  the rustorb-dds-ros2 `ros2_node` example to run (default:
#            built with cargo)
#   RUST_TYPEHASH  the rustorb-dds-ros2 `ros2_typehash` example to run
#            (default: built with cargo)
#   TYPELOOKUP_RMWS  the middlewares to run the TypeLookup cases with
#            (default: none): the `ros2_typelookup` example, of a type
#            that is not quite ROS 2's, must match ROS 2's demo talker
#            and listener through the TypeLookup service. They are for
#            ROS 2 distributions whose types are announced with a
#            TypeInformation and are FINAL, like Lyrical's with Fast DDS
#            3.6 (rustorb-dds#159)
#   RUST_TYPELOOKUP  the rustorb-dds `ros2_typelookup` example to run
#            (default: built with cargo when TYPELOOKUP_RMWS is set)
#   OUT      where to write the logs (default target/interop-ros2)
#   COUNT    messages each listener must hear (default 5)
#   TIMEOUT  seconds a listener waits (default 30)
#   ONLY     run only the cases whose name matches this extended regular
#            expression (default: all)

set -u
cd "$(dirname "$0")/.."
ROOT=$(pwd)
OUT=${OUT:-$ROOT/target/interop-ros2}
COUNT=${COUNT:-5}
TIMEOUT=${TIMEOUT:-30}
read -r -a RMW_LIST <<<"${RMWS:-rmw_fastrtps_cpp rmw_cyclonedds_cpp}"
read -r -a TYPELOOKUP_LIST <<<"${TYPELOOKUP_RMWS:-}"
mkdir -p "$OUT"

log() { echo "[ros2] $*"; }

if [ -z "${AMENT_PREFIX_PATH:-}" ]; then
  echo "ROS 2 is not sourced: source /opt/ros/<distro>/setup.bash first" >&2
  exit 2
fi
# ROS_DISTRO comes from the package ros_environment, which a minimal
# installation may not have: else take it from /opt/ros/<distro>.
if [ -z "${ROS_DISTRO:-}" ]; then
  ROS_DISTRO=$(echo "$AMENT_PREFIX_PATH" | tr ':' '\n' | sed -n 's|^/opt/ros/\([^/]*\)$|\1|p' | head -n 1)
fi
DEMO=$(echo "$AMENT_PREFIX_PATH" | tr ':' '\n' | while read -r p; do
  [ -x "$p/lib/demo_nodes_cpp/talker" ] && echo "$p/lib/demo_nodes_cpp" && break
done)
if [ -z "$DEMO" ]; then
  echo "demo_nodes_cpp is not installed" >&2
  exit 2
fi

# The type of /chatter: ROS 2 Lyrical's demo talker and listener use
# example_interfaces/msg/String, which demo_nodes_cpp then depends on
# instead of std_msgs. The rustorb-dds examples take it from
# ROS2_STRING_TYPE.
DEMO_XML="$DEMO/../../share/demo_nodes_cpp/package.xml"
if [ -r "$DEMO_XML" ] && ! grep -q '>std_msgs<' "$DEMO_XML"; then
  STRING_TYPE=example_interfaces/msg/String
  STRING_HASH=RIHS01_5509d866a579951f2fc6c19577c32605ba16f308cae7b498341d79536d4eb06b
else
  STRING_TYPE=std_msgs/msg/String
  STRING_HASH=RIHS01_df668c740482bbd48fb39d76a70dfd4bd59db1288021743503259e948f6b1a18
fi
export ROS2_STRING_TYPE=$STRING_TYPE

{
  echo "date: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "host: $(uname -srm)"
  [ -r /etc/os-release ] && . /etc/os-release && echo "os: $PRETTY_NAME"
  echo "rustorb-dds: $(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
  echo "ros: $ROS_DISTRO"
  echo "chatter type: $STRING_TYPE"
  for p in demo-nodes-cpp rmw-fastrtps-cpp rmw-cyclonedds-cpp fastrtps cyclonedds; do
    v=$(dpkg-query -W -f='${Version}' "ros-$ROS_DISTRO-$p" 2>/dev/null) && [ -n "$v" ] && echo "ros-$ROS_DISTRO-$p: $v"
  done
} > "$OUT/versions.txt"
cat "$OUT/versions.txt"

if [ -z "${RUST:-}" ]; then
  log "building the rustorb-dds ros2 example"
  cargo build --quiet --example ros2 || exit 1
  RUST="$ROOT/target/debug/examples/ros2"
fi
if [ -z "${RUST_SERVICE:-}" ]; then
  log "building the rustorb-dds ros2_service example"
  cargo build --quiet --example ros2_service || exit 1
  RUST_SERVICE="$ROOT/target/debug/examples/ros2_service"
fi

if [ -z "${RUST_NODE:-}" ]; then
  log "building the rustorb-dds-ros2 ros2_node and ros2_typehash examples"
  cargo build --quiet -p rustorb-dds-ros2 --example ros2_node --example ros2_typehash || exit 1
  RUST_NODE="$ROOT/target/debug/examples/ros2_node"
fi
RUST_TYPEHASH=${RUST_TYPEHASH:-$ROOT/target/debug/examples/ros2_typehash}
if [ ${#TYPELOOKUP_LIST[@]} -gt 0 ] && [ -z "${RUST_TYPELOOKUP:-}" ]; then
  log "building the rustorb-dds ros2_typelookup example"
  cargo build --quiet --example ros2_typelookup || exit 1
  RUST_TYPELOOKUP="$ROOT/target/debug/examples/ros2_typelookup"
fi

DOMAIN=110
FAILED=()
RESULTS=()

result() {
  local name=$1 ok=$2
  if [ "$ok" = 1 ]; then
    RESULTS+=("PASS $name")
  else
    RESULTS+=("FAIL $name")
    FAILED+=("$name")
    tail -n 20 "$OUT/$name"/*.log
  fi
}

# A ROS 2 talker, a rustorb-dds listener: the listener must hear COUNT
# messages "Hello World: <n>".
ros_to_rustorb() {
  local rmw=$1 name="$1-to-rustorb" dir="$OUT/$1-to-rustorb"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN \
    timeout -s INT $((TIMEOUT + 10)) "$DEMO/talker" >"$dir/talker.log" 2>&1 &
  local talker=$!
  timeout $((TIMEOUT + 5)) "$RUST" listener "$DOMAIN" "$COUNT" "$TIMEOUT" >"$dir/listener.log" 2>&1
  local rc=$?
  kill -INT "$talker" 2>/dev/null
  wait "$talker" 2>/dev/null
  local heard
  heard=$(grep -c "I heard: \[Hello World: [0-9]*\]" "$dir/listener.log")
  [ "$rc" -eq 0 ] && [ "$heard" -ge "$COUNT" ] && result "$name" 1 || result "$name" 0
}

# A rustorb-dds talker, a ROS 2 listener: the listener must hear all
# COUNT messages, 1 to COUNT, in order.
rustorb_to_ros() {
  local rmw=$1 name="rustorb-to-$1" dir="$OUT/rustorb-to-$1"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN RCUTILS_LOGGING_BUFFERED_STREAM=0 \
    timeout -s INT $((TIMEOUT + 10)) "$DEMO/listener" >"$dir/listener.log" 2>&1 &
  local listener=$!
  timeout $((TIMEOUT + 5)) "$RUST" talker "$DOMAIN" "$COUNT" 200 >"$dir/talker.log" 2>&1
  local rc=$?
  sleep 1
  kill -INT "$listener" 2>/dev/null
  wait "$listener" 2>/dev/null
  local heard want
  heard=$(grep -o "I heard: \[Hello World: [0-9]*\]" "$dir/listener.log" | grep -o "[0-9]*\]" | tr -d ']' | tr '\n' ' ')
  want=$(seq -s ' ' 1 "$COUNT")
  [ "$rc" -eq 0 ] && [ "$heard" = "$want " ] && result "$name" 1 || result "$name" 0
}

# A ROS 2 add_two_ints_client, a rustorb-dds server: the client must get
# the sum of 2 and 3.
ros_client_to_rustorb() {
  local rmw=$1 name="$1-client-to-rustorb" dir="$OUT/$1-client-to-rustorb"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  timeout $((TIMEOUT + 5)) "$RUST_SERVICE" server "$DOMAIN" 1 "$TIMEOUT" >"$dir/server.log" 2>&1 &
  local server=$!
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN RCUTILS_LOGGING_BUFFERED_STREAM=0 \
    timeout -s INT "$TIMEOUT" "$DEMO/add_two_ints_client" -a 2 -b 3 >"$dir/client.log" 2>&1
  wait "$server"
  local rc=$?
  grep -q "Result of add_two_ints: 5" "$dir/client.log" && [ "$rc" -eq 0 ] &&
    result "$name" 1 || result "$name" 0
}

# A rustorb-dds client, a ROS 2 add_two_ints_server: the client must get
# COUNT sums right.
rustorb_client_to_ros() {
  local rmw=$1 name="rustorb-client-to-$1" dir="$OUT/rustorb-client-to-$1"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN RCUTILS_LOGGING_BUFFERED_STREAM=0 \
    timeout -s INT $((TIMEOUT + 10)) "$DEMO/add_two_ints_server" >"$dir/server.log" 2>&1 &
  local server=$!
  timeout $((TIMEOUT + 5)) "$RUST_SERVICE" client "$DOMAIN" "$COUNT" "$TIMEOUT" >"$dir/client.log" 2>&1
  local rc=$?
  kill -INT "$server" 2>/dev/null
  wait "$server" 2>/dev/null
  local got
  got=$(grep -c "Result of add_two_ints: [0-9]*" "$dir/client.log")
  [ "$rc" -eq 0 ] && [ "$got" -eq "$COUNT" ] && result "$name" 1 || result "$name" 0
}

# The type hashes of every interface of the installation, and of the
# definitions built into rustorb-dds-ros2, against those ROS 2 ships.
typehashes() {
  local name="typehashes" dir="$OUT/typehashes"
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name"
  mkdir -p "$dir"
  "$RUST_TYPEHASH" all >"$dir/all.txt" 2>&1
  "$RUST_TYPEHASH" builtin >"$dir/builtin.txt" 2>&1
  python3 "$ROOT/interop/ros2_typehash.py" "$dir/all.txt" "$dir/builtin.txt" >"$dir/compare.log" 2>&1
  local rc=$?
  tail -n 30 "$dir/compare.log"
  [ "$rc" -eq 0 ] && result "$name" 1 || result "$name" 0
}

have_ros2_cli() {
  command -v ros2 >/dev/null 2>&1 && ros2 topic --help >/dev/null 2>&1 && ros2 node --help >/dev/null 2>&1
}

# Retries `ros2 ...` (with --no-daemon) until its output matches the
# extended regular expression $1, or TIMEOUT passes; the output goes to $2.
ros2_until() {
  local want=$1 out=$2
  shift 2
  local end=$((SECONDS + TIMEOUT))
  while [ $SECONDS -lt $end ]; do
    timeout 20 ros2 "$@" >"$out" 2>&1
    grep -Eq "$want" "$out" && return 0
    sleep 1
  done
  return 1
}

# The rustorb-dds-ros2 talker: ROS 2's tools must see its node, the node
# and the type hash of its writer on /chatter, and its messages on
# /cmd_vel (geometry_msgs/msg/Twist).
node_to_ros() {
  local rmw=$1 name="rustorb-node-to-$1" dir="$OUT/rustorb-node-to-$1"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  if ! have_ros2_cli; then RESULTS+=("SKIP $name (no ros2 node / ros2 topic)"); return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  timeout $((4 * TIMEOUT)) "$RUST_NODE" talker "$DOMAIN" 100000 200 >"$dir/talker.log" 2>&1 &
  local talker=$! ok=1
  export RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN
  ros2_until '^/rustorb_talker$' "$dir/node_list.log" node list --no-daemon || ok=0
  ros2_until 'Node name: rustorb_talker' "$dir/topic_info.log" topic info -v /chatter --no-daemon || ok=0
  grep -q "$STRING_HASH" "$dir/topic_info.log" || ok=0
  timeout "$TIMEOUT" ros2 topic echo --once /cmd_vel geometry_msgs/msg/Twist >"$dir/echo.log" 2>&1
  grep -A1 '^linear:' "$dir/echo.log" | grep -Eq '^  x: [0-9.]*[1-9]' || ok=0
  unset RMW_IMPLEMENTATION ROS_DOMAIN_ID
  kill "$talker" 2>/dev/null
  wait "$talker" 2>/dev/null
  result "$name" "$ok"
}

# ROS 2's talker, and `ros2 topic pub` of a geometry_msgs/msg/Twist: the
# rustorb-dds-ros2 listeners must hear them, and see the type hash in
# the USER_DATA of the writers.
ros_to_node() {
  local rmw=$1 name="$1-to-rustorb-node" dir="$OUT/$1-to-rustorb-node"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  local ok=1
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN \
    timeout -s INT $((TIMEOUT + 10)) "$DEMO/talker" >"$dir/talker.log" 2>&1 &
  local talker=$!
  timeout $((TIMEOUT + 5)) "$RUST_NODE" listener "$DOMAIN" "$COUNT" "$TIMEOUT" >"$dir/listener.log" 2>&1 || ok=0
  kill -INT "$talker" 2>/dev/null
  wait "$talker" 2>/dev/null
  [ "$(grep -c "I heard: \\[Hello World: [0-9]*\\] (${STRING_HASH:0:15}" "$dir/listener.log")" -ge "$COUNT" ] || ok=0
  # The graph: the talker's publisher with its node, read from
  # ros_discovery_info.
  grep -q "graph: /[a-zA-Z_0-9/]* publishes /chatter $STRING_TYPE" "$dir/listener.log" || ok=0
  if have_ros2_cli; then
    RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN \
      timeout -s INT $((TIMEOUT + 10)) ros2 topic pub -r 5 /cmd_vel geometry_msgs/msg/Twist \
      '{linear: {x: 2.5}}' >"$dir/pub.log" 2>&1 &
    local pub=$!
    timeout $((TIMEOUT + 5)) "$RUST_NODE" twist_listener "$DOMAIN" 3 "$TIMEOUT" >"$dir/twist_listener.log" 2>&1 || ok=0
    kill -INT "$pub" 2>/dev/null
    wait "$pub" 2>/dev/null
    [ "$(grep -c 'I heard: linear.x 2.5 (RIHS01_' "$dir/twist_listener.log")" -ge 3 ] || ok=0
  fi
  result "$name" "$ok"
}

# A ROS 2 talker, the rustorb-dds `ros2_typelookup` reader of a type
# with another TypeIdentifier (`string<256> data`): the reader must match
# the talker's writer once the TypeObjects of its type have come by
# TypeLookup (rustorb-dds#159). ROS 2's side gets ours too, but Fast DDS
# 3.6 does not match types that are not the same, so no data is checked.
typelookup_ros_to_rustorb() {
  local rmw=$1 name="$1-typelookup-to-rustorb" dir="$OUT/$1-typelookup-to-rustorb"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN \
    timeout -s INT $((TIMEOUT + 10)) "$DEMO/talker" >"$dir/talker.log" 2>&1 &
  local talker=$!
  timeout $((TIMEOUT + 5)) "$RUST_TYPELOOKUP" match-reader "$DOMAIN" "$TIMEOUT" >"$dir/reader.log" 2>&1
  local rc=$?
  kill -INT "$talker" 2>/dev/null
  wait "$talker" 2>/dev/null
  [ "$rc" -eq 0 ] && result "$name" 1 || result "$name" 0
}

# A ROS 2 listener, the rustorb-dds `ros2_typelookup` writer: the same
# the other way.
typelookup_rustorb_to_ros() {
  local rmw=$1 name="rustorb-typelookup-to-$1" dir="$OUT/rustorb-typelookup-to-$1"
  DOMAIN=$((DOMAIN + 1))
  if [ -n "${ONLY:-}" ] && ! [[ $name =~ $ONLY ]]; then return; fi
  log "$name (domain $DOMAIN)"
  mkdir -p "$dir"
  RMW_IMPLEMENTATION=$rmw ROS_DOMAIN_ID=$DOMAIN \
    timeout -s INT $((TIMEOUT + 10)) "$DEMO/listener" >"$dir/listener.log" 2>&1 &
  local listener=$!
  timeout $((TIMEOUT + 5)) "$RUST_TYPELOOKUP" match-writer "$DOMAIN" "$TIMEOUT" >"$dir/writer.log" 2>&1
  local rc=$?
  kill -INT "$listener" 2>/dev/null
  wait "$listener" 2>/dev/null
  [ "$rc" -eq 0 ] && result "$name" 1 || result "$name" 0
}

for rmw in "${RMW_LIST[@]}"; do
  ros_to_rustorb "$rmw"
  rustorb_to_ros "$rmw"
  ros_client_to_rustorb "$rmw"
  rustorb_client_to_ros "$rmw"
done
typehashes
for rmw in "${RMW_LIST[@]}"; do
  node_to_ros "$rmw"
  ros_to_node "$rmw"
done
for rmw in "${TYPELOOKUP_LIST[@]}"; do
  typelookup_ros_to_rustorb "$rmw"
  typelookup_rustorb_to_ros "$rmw"
done

printf '%s\n' "${RESULTS[@]}" | tee "$OUT/results.txt"
[ ${#FAILED[@]} -eq 0 ]
