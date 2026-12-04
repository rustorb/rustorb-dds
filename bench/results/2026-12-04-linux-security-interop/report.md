Run: `2026-12-04-linux-security-interop`
on Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz (12 CPUs), Linux-7.0.0-44-generic-x86_64-with-glibc2.43; rustorb-dds 724db4a; rustorb 0.4.0, cyclonedds 0.10.5-1build1.
Warm-up 1.0 s, 5.0 s measured, median of 3 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb↔cyclonedds udp+none | rustorb↔cyclonedds udp+sign | rustorb↔cyclonedds udp+encrypt | cyclonedds↔rustorb udp+none | cyclonedds↔rustorb udp+sign | cyclonedds↔rustorb udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 38.3 | 57.4 | 57.8 | 39.0 | 58.5 | 61.7 |
| 4 KiB | 39.5 | 58.0 | 71.8 | 44.7 | 66.8 | 72.9 |
| 64 KiB | 130.8 | lost | lost | 129.1 | lost | lost |

In this table the runs of a cell differed by 4 % (median over the cells), 855 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb↔cyclonedds udp+none | rustorb↔cyclonedds udp+sign | rustorb↔cyclonedds udp+encrypt | cyclonedds↔rustorb udp+none | cyclonedds↔rustorb udp+sign | cyclonedds↔rustorb udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 78.5 | 524.3 | 617.2 | 77.8 | 104.0 | 628.3 |
| 4 KiB | 83.7 | 657.1 | 119.1 | 82.9 | 109.4 | 121.1 |
| 64 KiB | 211.7 | lost | lost | 202.8 | lost | lost |

In this table the runs of a cell differed by 24 % (median over the cells), 509 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds↔rustorb udp+encrypt reliable | 17.2 | 11.8 | 13.7 | 7.6 |
| cyclonedds↔rustorb udp+none reliable | 10.6 | 12.3 | 12.5 | 6.5 |
| cyclonedds↔rustorb udp+sign reliable | 17.1 | 11.5 | 14.6 | 7.7 |
| rustorb↔cyclonedds udp+encrypt reliable | 5.9 | 7.3 | 8.4 | 12.8 |
| rustorb↔cyclonedds udp+none reliable | 12.1 | 10.9 | 7.5 | 11.2 |
| rustorb↔cyclonedds udp+sign reliable | 5.6 | 7.0 | 8.4 | 12.8 |
