Run: `2026-12-03-linux-security`
on Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz (12 CPUs), Linux-7.0.0-44-generic-x86_64-with-glibc2.43; rustorb-dds 724db4a; rustorb 0.4.0, cyclonedds 0.10.5-1build1.
Warm-up 1.0 s, 5.0 s measured, median of 5 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+auth | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 43.3 | 44.7 | 51.0 | 52.7 | 35.2 | 34.6 | 66.1 | 68.6 |
| 4 KiB | 46.4 | 48.3 | 55.3 | 65.7 | 38.0 | 38.8 | 73.0 | 72.6 |
| 64 KiB | 114.2 | 122.8 | 225.8 | 653.8 | 93.7 | 93.1 | 273.3 | 644.1 |

In this table the runs of a cell differed by 21 % (median over the cells), 909 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+auth | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 489.9 | 82.4 | 574.1 | 623.0 | 51.0 | 51.2 | 98.2 | 686.0 |
| 4 KiB | 83.5 | 75.9 | 95.1 | 88.5 | 53.2 | 53.8 | 108.6 | 102.9 |
| 64 KiB | 198.1 | 242.1 | 368.6 | 757.3 | 134.2 | 133.9 | 369.5 | 807.6 |

In this table the runs of a cell differed by 72 % (median over the cells), 656 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+auth | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 38.3 | 37.6 | 30.4 | 29.3 | 56.6 | 56.8 | 30.8 | 30.1 |
| 4 KiB | 4,221 | 3,995 | 3,099 | 2,560 | 4,844 | 4,729 | 2,860 | 2,623 |
| 64 KiB | 13,354 | 13,275 | 8,280 | 5,824 | 13,023 | 12,973 | 5,650 | 4,681 |

In this table the runs of a cell differed by 7 % (median over the cells), 27 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+auth reliable | 10.7 | 10.9 | 16.8 | 14.5 |
| cyclonedds udp+encrypt reliable | 9.6 | 9.9 | 14.9 | 14.5 |
| cyclonedds udp+none reliable | 10.8 | 10.8 | 12.7 | 10.3 |
| cyclonedds udp+sign reliable | 10.3 | 10.4 | 15.6 | 14.5 |
| rustorb udp+auth reliable | 11.2 | 11.5 | 8.8 | 7.7 |
| rustorb udp+encrypt reliable | 9.3 | 9.8 | 8.4 | 8.0 |
| rustorb udp+none reliable | 11.3 | 11.6 | 7.6 | 6.4 |
| rustorb udp+sign reliable | 10.3 | 10.8 | 8.6 | 8.0 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+auth reliable | 6.7 | 5.6 | 26.8 | 13.1 |
| cyclonedds udp+encrypt reliable | 7.4 | 5.4 | 12.7 | 13.4 |
| cyclonedds udp+none reliable | 6.7 | 5.5 | 8.8 | 8.9 |
| cyclonedds udp+sign reliable | 7.4 | 5.1 | 12.9 | 13.4 |
| rustorb udp+auth reliable | 7.9 | 6.7 | 7.5 | 12.5 |
| rustorb udp+encrypt reliable | 7.4 | 6.6 | 8.0 | 10.5 |
| rustorb udp+none reliable | 7.5 | 6.7 | 6.4 | 11.3 |
| rustorb udp+sign reliable | 7.9 | 6.7 | 7.6 | 11.2 |
