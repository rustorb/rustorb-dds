Run: `2026-12-01-container-rustdds-3`
on Intel(R) Xeon(R) Processor @ 2.30GHz (4 CPUs), Linux-6.18.44-fc-v1045-x86_64-with-glibc2.39, in a container; rustorb-dds 61a7b51; rustorb 0.4.0, rustdds 0.15.1.
Warm-up 1.0 s, 5.0 s measured, median of 3 runs.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp | rustdds udp | rustorb→rustdds udp | rustdds→rustorb udp |
|---:|---:|---:|---:|---:|
| 1 KiB | 1,082 | 499.0 | 1,245 | 394.6 |
| 16 KiB | 14,141 | 2,904 | 13,690 | 2,779 |
| 64 KiB | 13,021 | 3,054 | 9,492 | 899.9 |
| 256 KiB | 16,122 | 3,131 | 16,122 | 2,001 |
| 1 MiB | 11,915 | 156.0 | 15,250 | 1,579 |

In this table the runs of a cell differed by 17 % (median over the cells), 295 % at most.

Samples lost, reliable:

| size | rustorb udp | rustdds udp | rustorb→rustdds udp | rustdds→rustorb udp |
|---:|---:|---:|---:|---:|
| 1 KiB | 0 | 271 | 161 | 0 |
| 16 KiB | 0 | 137 | 201 | 0 |
| 64 KiB | 0 | 2 | 0 | 0 |
| 256 KiB | 0 | 26 | 0 | 0 |
| 1 MiB | 0 | 0 | 0 | 0 |

### Throughput, best-effort (Mbit/s of payload received)

| size | rustorb udp | rustdds udp | rustorb→rustdds udp | rustdds→rustorb udp |
|---:|---:|---:|---:|---:|
| 1 KiB | 2,603 | 14.4 | 1,845 | 22.5 |
| 16 KiB | 20,783 | 2,645 | – | 1,897 |
| 64 KiB | 20,551 | 5,827 | – | 5,146 |
| 256 KiB | 18,680 | 5,287 | – | 4,926 |
| 1 MiB | 16,925 | 4,760 | – | 4,847 |

In this table the runs of a cell differed by 24 % (median over the cells), 771 % at most.

Samples lost, best-effort:

| size | rustorb udp | rustdds udp | rustorb→rustdds udp | rustdds→rustorb udp |
|---:|---:|---:|---:|---:|
| 1 KiB | 393 | 702569 | 1291702 | 2525777 |
| 16 KiB | 155917 | 2844664 | – | 2717036 |
| 64 KiB | 82027 | 931183 | – | 624345 |
| 256 KiB | 35758 | 259790 | – | 187523 |
| 1 MiB | 264 | 30762 | – | 37913 |

### Killed for memory

These runs were stopped when a side's resident set grew past the limit; they have no numbers.

- `throughput-rustdds-rustorb-udp-best-effort-1048576`: the measuring side, over 3072 MiB
- `throughput-rustdds-rustorb-udp-best-effort-16384`: the measuring side, over 3072 MiB
- `throughput-rustdds-rustorb-udp-best-effort-262144`: the measuring side, over 3072 MiB
- `throughput-rustdds-rustorb-udp-best-effort-65536`: the measuring side, over 3072 MiB
- `throughput-rustdds-udp-reliable-65536`: the other side, over 3072 MiB

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| rustdds udp best-effort | 6.4 | 71.8 | 98.0 | 117.5 |
| rustdds udp reliable | 5.5 | 6.3 | 29.8 | 1,821 |
| rustdds→rustorb udp best-effort | 8.7 | 71.0 | 14.1 | 117.0 |
| rustdds→rustorb udp reliable | 5.2 | 4.9 | 18.5 | 950.5 |
| rustorb udp best-effort | 9.7 | 6.0 | 130.3 | 5.4 |
| rustorb udp reliable | 8.2 | 6.0 | 20.1 | 11.0 |
| rustorb→rustdds udp best-effort | 1.9 | 1.9 | 3,096 | 5.3 |
| rustorb→rustdds udp reliable | 7.5 | 5.9 | 27.4 | 11.8 |
