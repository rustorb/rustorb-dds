Run: `2026-12-02-windows-security-rustorb`
on AMD Ryzen 7 260 w/ Radeon 780M Graphics (16 CPUs), Windows-11-10.0.26300-SP0; rustorb-dds 7b1d23a; rustorb 0.4.0.
Warm-up 1.0 s, 5.0 s measured, median of 3 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt |
|---:|---:|---:|---:|---:|
| 32 B | 41.4 | 42.1 | 47.2 | 59.5 |
| 4 KiB | 43.7 | 44.5 | 51.6 | 53.3 |
| 64 KiB | 132.2 | 156.3 | 176.2 | 180.8 |

In this table the runs of a cell differed by 1 % (median over the cells), 96 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt |
|---:|---:|---:|---:|---:|
| 32 B | 63.0 | 59.5 | 71.0 | 143.9 |
| 4 KiB | 73.5 | 72.6 | 85.0 | 118.5 |
| 64 KiB | 231.1 | 246.9 | 337.6 | 351.6 |

In this table the runs of a cell differed by 17 % (median over the cells), 68 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp+none | rustorb udp+auth | rustorb udp+sign | rustorb udp+encrypt |
|---:|---:|---:|---:|---:|
| 32 B | 38.2 | 38.0 | 33.1 | 32.6 |
| 4 KiB | 4,435 | 4,437 | 3,685 | 3,489 |
| 64 KiB | 11,273 | 11,123 | 8,022 | 7,676 |

In this table the runs of a cell differed by 1 % (median over the cells), 4 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| rustorb udp+auth reliable | 10.7 | 11.6 | 10.6 | 9.2 |
| rustorb udp+encrypt reliable | 11.0 | 11.1 | 10.3 | 9.4 |
| rustorb udp+none reliable | 11.3 | 11.8 | 9.3 | 7.9 |
| rustorb udp+sign reliable | 11.4 | 11.5 | 10.5 | 9.4 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| rustorb udp+auth reliable | 6.6 | 6.4 | 9.0 | 16.6 |
| rustorb udp+encrypt reliable | 6.4 | 6.5 | 9.4 | 16.7 |
| rustorb udp+none reliable | 6.6 | 6.4 | 7.6 | 15.2 |
| rustorb udp+sign reliable | 6.7 | 6.4 | 9.1 | 16.7 |
