Run: `2026-12-01-container-security`
on Intel(R) Xeon(R) Processor @ 2.30GHz (4 CPUs), Linux-6.18.44-fc-v1045-x86_64-with-glibc2.39, in a container; rustorb-dds 7c6faf7; rustorb 0.4.0, cyclonedds 0.10.4-1.1build3.
Warm-up 1.0 s, 3.0 s measured, median of 3 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 4 KiB | 78.9 | 88.4 | 95.3 | 73.8 | 90.2 | 96.3 |
| 64 KiB | 168.1 | 300.9 | 321.1 | 157.7 | 207.3 | 214.7 |

In this table the runs of a cell differed by 7 % (median over the cells), 23 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 4 KiB | 120.8 | 132.0 | 147.9 | 110.0 | 133.2 | 141.0 |
| 64 KiB | 275.4 | 442.7 | 549.8 | 206.6 | 297.9 | 341.5 |

In this table the runs of a cell differed by 13 % (median over the cells), 64 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 4 KiB | 4,347 | 3,428 | 2,776 | 2,905 | 1,423 | 1,374 |
| 64 KiB | 12,743 | 7,566 | 6,476 | 12,294 | 6,057 | 6,381 |

In this table the runs of a cell differed by 11 % (median over the cells), 23 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+encrypt reliable | 4.5 | 4.4 | 13.2 | 13.0 |
| cyclonedds udp+none reliable | 4.2 | 4.2 | 9.5 | 9.3 |
| cyclonedds udp+sign reliable | 4.5 | 4.6 | 13.1 | 12.9 |
| rustorb udp+encrypt reliable | 4.4 | 4.6 | 8.0 | 7.9 |
| rustorb udp+none reliable | 4.4 | 4.7 | 6.5 | 6.5 |
| rustorb udp+sign reliable | 4.1 | 4.5 | 8.0 | 7.7 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+encrypt reliable | 4.2 | 1.6 | 12.6 | 11.7 |
| cyclonedds udp+none reliable | 4.3 | 1.9 | 9.7 | 8.1 |
| cyclonedds udp+sign reliable | 4.3 | 1.6 | 12.7 | 11.7 |
| rustorb udp+encrypt reliable | 5.4 | 4.3 | 13.1 | 10.0 |
| rustorb udp+none reliable | 5.4 | 3.7 | 12.4 | 9.3 |
| rustorb udp+sign reliable | 5.5 | 4.2 | 11.5 | 10.2 |
