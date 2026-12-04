Run: `2026-12-04-linux-performance-security`
on Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz (12 CPUs), Linux-7.0.0-44-generic-x86_64-with-glibc2.43; rustorb-dds 1dd4313; rustorb 0.4.0, cyclonedds 0.10.5-1build1.
Warm-up 1.0 s, 5.0 s measured, median of 5 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 45.3 | 45.2 | 52.4 | 32.0 | 66.6 | 67.5 |
| 4 KiB | 43.4 | 58.5 | 64.4 | 39.3 | 73.7 | 79.4 |
| 64 KiB | 104.6 | 244.2 | 348.4 | 102.6 | 284.3 | 360.6 |

In this table the runs of a cell differed by 17 % (median over the cells), 35 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 83.4 | 88.2 | 94.9 | 48.8 | 98.9 | 97.2 |
| 4 KiB | 71.6 | 100.2 | 92.3 | 54.6 | 96.9 | 107.8 |
| 64 KiB | 189.0 | 369.6 | 487.9 | 139.5 | 370.6 | 421.2 |

In this table the runs of a cell differed by 18 % (median over the cells), 37 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp+none | rustorb udp+sign | rustorb udp+encrypt | cyclonedds udp+none | cyclonedds udp+sign | cyclonedds udp+encrypt |
|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 38.4 | 30.3 | 28.4 | 56.5 | 30.4 | 29.6 |
| 4 KiB | 4,290 | 3,169 | 2,661 | 4,928 | 2,853 | 2,515 |
| 64 KiB | 13,787 | 8,036 | 5,778 | 12,722 | 5,553 | 4,840 |

In this table the runs of a cell differed by 7 % (median over the cells), 11 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+encrypt reliable | 10.3 | 10.3 | 15.3 | 14.5 |
| cyclonedds udp+none reliable | 10.8 | 11.0 | 12.7 | 10.4 |
| cyclonedds udp+sign reliable | 10.6 | 10.7 | 15.9 | 14.5 |
| rustorb udp+encrypt reliable | 10.1 | 10.5 | 8.7 | 8.0 |
| rustorb udp+none reliable | 11.6 | 11.9 | 7.5 | 6.3 |
| rustorb udp+sign reliable | 10.5 | 11.0 | 8.9 | 8.1 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp+encrypt reliable | 7.2 | 5.2 | 12.8 | 13.4 |
| cyclonedds udp+none reliable | 6.5 | 5.5 | 8.4 | 8.9 |
| cyclonedds udp+sign reliable | 7.4 | 5.1 | 12.8 | 13.4 |
| rustorb udp+encrypt reliable | 7.4 | 6.6 | 7.7 | 11.0 |
| rustorb udp+none reliable | 7.6 | 6.7 | 11.8 | 11.5 |
| rustorb udp+sign reliable | 7.8 | 6.7 | 7.6 | 11.4 |
