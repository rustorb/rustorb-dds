Run: `2026-12-02-container-security`
on Intel(R) Xeon(R) Processor @ 2.30GHz (4 CPUs), Linux-6.18.44-fc-v1045-x86_64-with-glibc2.39, in a container; rustorb-dds fbd0f85; rustorb 0.4.0, cyclonedds 0.10.4-1.1build3.
Warm-up 1.0 s, 3.0 s measured, median of 3 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 4 KiB | 74.9 | 79.9 | 78.7 | 61.5 | 83.2 | 79.9 |
| 64 KiB | 156.8 | 268.2 | 275.0 | 125.8 | 187.5 | 189.1 |

In this table the runs of a cell differed by 7 % (median over the cells), 15 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 4 KiB | 109.4 | 126.9 | 114.3 | 97.3 | 122.8 | 117.4 |
| 64 KiB | 218.8 | 337.9 | 384.4 | 175.1 | 250.7 | 269.9 |

In this table the runs of a cell differed by 12 % (median over the cells), 28 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 4 KiB | 4,926 | 3,543 | 2,826 | 2,802 | 1,632 | 1,570 |
| 64 KiB | 11,274 | 7,235 | 6,678 | 13,732 | 6,176 | 5,816 |

In this table the runs of a cell differed by 5 % (median over the cells), 15 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+encrypt reliable | 4.6 | 4.7 | 13.0 | 12.8 |
| cyclonedds udp+none reliable | 4.1 | 4.3 | 9.5 | 9.2 |
| cyclonedds udp+sign reliable | 4.6 | 4.7 | 13.0 | 12.7 |
| rustorb udp+encrypt reliable | 4.1 | 4.8 | 8.0 | 7.8 |
| rustorb udp+none reliable | 4.6 | 4.5 | 6.6 | 6.5 |
| rustorb udp+sign reliable | 4.0 | 4.8 | 8.1 | 7.8 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+encrypt reliable | 4.4 | 1.6 | 12.4 | 11.6 |
| cyclonedds udp+none reliable | 4.4 | 1.9 | 9.1 | 8.1 |
| cyclonedds udp+sign reliable | 4.4 | 1.6 | 13.7 | 11.5 |
| rustorb udp+encrypt reliable | 5.2 | 4.2 | 10.9 | 9.8 |
| rustorb udp+none reliable | 5.4 | 3.9 | 12.5 | 9.9 |
| rustorb udp+sign reliable | 5.7 | 4.2 | 11.3 | 10.1 |
