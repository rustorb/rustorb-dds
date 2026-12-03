Run: `2026-12-03-windows-security`
on AMD Ryzen 7 260 w/ Radeon 780M Graphics (16 CPUs), Windows-11-10.0.26300-SP0; rustorb-dds 4fc68ce; rustorb 0.4.0.
Warm-up 1.0 s, 5.0 s measured, median of 5 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+auth | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 40.9 | 41.6 | 46.4 | 47.0 | 33.5 | 33.8 | 53.3 | 53.9 |
| 4 KiB | 43.8 | 44.4 | 51.1 | 52.6 | 37.2 | 37.1 | 57.6 | 59.1 |
| 64 KiB | 121.0 | 132.0 | 172.3 | 182.4 | 101.8 | 102.1 | 172.7 | 185.8 |

In this table the runs of a cell differed by 2 % (median over the cells), 13 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+auth | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 64.7 | 66.3 | 75.0 | 71.1 | 50.1 | 49.4 | 80.9 | 87.7 |
| 4 KiB | 81.1 | 75.2 | 90.2 | 84.0 | 56.4 | 56.0 | 94.0 | 90.3 |
| 64 KiB | 254.9 | 260.8 | 362.4 | 374.0 | 237.8 | 226.6 | 410.6 | 430.1 |

In this table the runs of a cell differed by 17 % (median over the cells), 42 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+auth | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 38.9 | 38.5 | 33.0 | 32.4 | 56.3 | 56.3 | 28.6 | 28.2 |
| 4 KiB | 4,487 | 4,416 | 3,658 | 3,460 | 5,210 | 5,243 | 3,025 | 2,936 |
| 64 KiB | 11,392 | 11,212 | 8,189 | 7,497 | 12,656 | 12,367 | 7,235 | 6,643 |

In this table the runs of a cell differed by 3 % (median over the cells), 10 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+auth reliable | 10.8 | 11.0 | 17.5 | 16.2 |
| cyclonedds udp+encrypt reliable | 10.7 | 10.6 | 17.0 | 16.6 |
| cyclonedds udp+none reliable | 10.7 | 10.5 | 13.8 | 12.4 |
| cyclonedds udp+sign reliable | 10.8 | 10.5 | 17.0 | 16.6 |
| rustorb udp+auth reliable | 11.0 | 11.8 | 10.5 | 9.2 |
| rustorb udp+encrypt reliable | 11.2 | 11.1 | 10.6 | 9.4 |
| rustorb udp+none reliable | 11.4 | 11.4 | 9.3 | 7.9 |
| rustorb udp+sign reliable | 11.2 | 11.4 | 10.5 | 9.3 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+auth reliable | 7.4 | 5.9 | 16.2 | 15.8 |
| cyclonedds udp+encrypt reliable | 8.6 | 4.4 | 15.5 | 16.1 |
| cyclonedds udp+none reliable | 7.2 | 5.8 | 11.9 | 12.0 |
| cyclonedds udp+sign reliable | 8.5 | 4.5 | 15.6 | 16.1 |
| rustorb udp+auth reliable | 6.6 | 6.5 | 9.1 | 16.6 |
| rustorb udp+encrypt reliable | 6.8 | 6.4 | 9.2 | 16.7 |
| rustorb udp+none reliable | 6.8 | 6.5 | 8.1 | 15.2 |
| rustorb udp+sign reliable | 6.9 | 6.5 | 9.3 | 16.7 |
