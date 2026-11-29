#!/usr/bin/env python3
"""Compares the RIHS01 type hashes rustorb-dds-ros2 computes with those
a ROS 2 installation ships.

    ros2_typehash.py COMPUTED [MORE...]

COMPUTED are the outputs of the example `ros2_typehash` (lines
`pkg/msg/Name RIHS01_...`, or `pkg/msg/Name ERROR ...`). ROS 2 (Jazzy)
installs, next to each `share/<pkg>/msg/Name.msg`, a `Name.json` with
the type's description and the hashes of the type and of those it uses;
this script reads every one under AMENT_PREFIX_PATH (a black box: the
files as distributed) and takes each object with `type_name` and
`hash_string`. Exits 1 when a hash differs, a type failed, or no hash was
compared.
"""

import json
import os
import sys


def shipped():
    hashes = {}

    def walk(v):
        if isinstance(v, dict):
            name, h = v.get("type_name"), v.get("hash_string")
            if isinstance(name, str) and isinstance(h, str) and h.startswith("RIHS01_"):
                hashes.setdefault(name, set()).add(h)
            for x in v.values():
                walk(x)
        elif isinstance(v, list):
            for x in v:
                walk(x)

    for prefix in filter(None, os.environ.get("AMENT_PREFIX_PATH", "").split(os.pathsep)):
        share = os.path.join(prefix, "share")
        if not os.path.isdir(share):
            continue
        for pkg in sorted(os.listdir(share)):
            for kind in ("msg", "srv", "action"):
                d = os.path.join(share, pkg, kind)
                if not os.path.isdir(d):
                    continue
                for f in sorted(os.listdir(d)):
                    if f.endswith(".json"):
                        try:
                            with open(os.path.join(d, f), encoding="utf-8") as fp:
                                walk(json.load(fp))
                        except (OSError, ValueError) as e:
                            print(f"skip {d}/{f}: {e}")
    return hashes


def main():
    ros = shipped()
    print(f"{len(ros)} hashes shipped")
    same, differ, failed, unknown = 0, [], [], 0
    for path in sys.argv[1:]:
        with open(path, encoding="utf-8") as fp:
            for line in fp:
                parts = line.split(maxsplit=1)
                if len(parts) != 2:
                    continue
                name, rest = parts[0], parts[1].strip()
                if rest.startswith("ERROR"):
                    failed.append(f"{name}: {rest}")
                elif name not in ros:
                    unknown += 1
                elif rest in ros[name]:
                    same += 1
                else:
                    differ.append(f"{name}: rustorb {rest}, ROS 2 {sorted(ros[name])}")
    for d in differ:
        print("DIFFER", d)
    for f in failed:
        print("FAILED", f)
    print(f"{same} same, {len(differ)} differ, {len(failed)} failed, {unknown} not shipped")
    if differ or failed or same == 0:
        sys.exit(1)


if __name__ == "__main__":
    main()
