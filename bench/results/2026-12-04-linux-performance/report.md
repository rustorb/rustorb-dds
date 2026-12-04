Run: `2026-12-04-linux-performance`
on Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz (12 CPUs), Linux-7.0.0-44-generic-x86_64-with-glibc2.43; rustorb-dds 1dd4313; rustorb 0.4.0, cyclonedds 0.10.5-1build1.
Warm-up 1.0 s, 5.0 s measured, median of 5 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp | cyclonedds udp |
|---:|---:|---:|
| 16 KiB | 50.1 | 53.0 |
| 32 KiB | 58.3 | 65.7 |
| 64 KiB | 114.9 | 93.8 |
| 128 KiB | 172.2 | 161.9 |
| 256 KiB | 391.8 | 343.8 |
| 512 KiB | 636.3 | 643.3 |

In this table the runs of a cell differed by 11 % (median over the cells), 17 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp | cyclonedds udp |
|---:|---:|---:|
| 16 KiB | 80.2 | 110.6 |
| 32 KiB | 91.2 | 105.5 |
| 64 KiB | 198.2 | 136.8 |
| 128 KiB | 261.8 | 231.2 |
| 256 KiB | 514.6 | 440.3 |
| 512 KiB | 797.2 | 820.3 |

In this table the runs of a cell differed by 12 % (median over the cells), 17 % at most.

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp reliable | 23.3 | 23.4 | 12.8 | 12.1 |
| rustorb udp reliable | 24.9 | 25.3 | 8.8 | 7.8 |
