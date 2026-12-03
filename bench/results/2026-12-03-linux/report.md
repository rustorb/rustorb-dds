Run: `2026-12-03-linux`
on Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz (12 CPUs), Linux-7.0.0-44-generic-x86_64-with-glibc2.43; rustorb-dds 724db4a; rustorb 0.4.0, rustorb-listener 0.4.0, cyclonedds 0.10.5-1build1, cyclonedds-ddsperf 0.10.5-1build1.
Warm-up 1.0 s, 5.0 s measured, median of 3 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 44.5 | 44.2 | 31.6 | 32.4 | 34.6 | 20.6 | 10.5 | 10.6 | 36.0 | 39.4 |
| 64 B | 44.0 | 45.2 | 30.6 | 33.8 | 34.4 | 26.4 | – | – | 34.7 | 40.1 |
| 128 B | 43.2 | 43.8 | 31.5 | 34.3 | 31.5 | 23.6 | – | – | 35.8 | 36.4 |
| 256 B | 43.6 | 43.6 | 32.4 | 32.2 | 33.3 | 22.5 | – | – | 36.1 | 36.8 |
| 512 B | 44.4 | 40.6 | 31.0 | 33.1 | 32.4 | 24.2 | – | – | 36.2 | 39.8 |
| 1 KiB | 44.1 | 45.9 | 31.8 | 33.6 | 35.8 | 26.4 | 11.4 | 10.9 | 37.8 | 40.8 |
| 2 KiB | 44.5 | 46.0 | 33.0 | 34.9 | 37.3 | 24.3 | – | – | 37.8 | 42.1 |
| 4 KiB | 43.6 | 45.9 | 48.0 | 35.1 | 35.0 | 27.5 | – | – | 40.7 | 43.8 |
| 8 KiB | 47.8 | 46.9 | 36.7 | 37.5 | 42.1 | 25.9 | – | – | 45.2 | 47.4 |
| 16 KiB | 54.7 | 52.3 | 40.4 | 39.0 | 50.6 | 27.1 | 16.2 | 16.2 | 61.4 | 64.3 |
| 32 KiB | 63.8 | 59.7 | 61.9 | 45.5 | 72.5 | 30.8 | – | – | 83.7 | 81.7 |
| 64 KiB | 120.5 | 121.3 | 141.0 | 111.4 | 93.9 | 36.8 | 40.6 | 40.2 | 124.3 | 139.8 |
| 128 KiB | 186.1 | 193.7 | 153.3 | 183.7 | 163.6 | 52.2 | – | – | 234.4 | 242.6 |
| 256 KiB | 420.7 | 400.7 | 381.3 | 400.1 | 345.6 | 288.5 | – | – | 447.5 | 458.8 |
| 512 KiB | 641.3 | 690.7 | 538.4 | 813.2 | 636.2 | 535.8 | – | – | 780.0 | 787.3 |
| 1 MiB | 1,278 | 1,311 | 1,180 | 1,667 | 1,305 | 987.9 | 769.3 | 774.8 | 2,617 | 1,568 |

In this table the runs of a cell differed by 10 % (median over the cells), 108 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 505.2 | 91.1 | 102.1 | 94.3 | 50.7 | 36.6 | 19.8 | 19.8 | 73.6 | 89.2 |
| 64 B | 84.5 | 90.6 | 93.2 | 93.5 | 50.1 | 40.2 | – | – | 69.7 | 80.2 |
| 128 B | 82.7 | 91.3 | 93.3 | 94.1 | 50.4 | 39.0 | – | – | 64.2 | 73.1 |
| 256 B | 82.9 | 91.5 | 95.4 | 95.9 | 49.2 | 37.1 | – | – | 76.7 | 77.5 |
| 512 B | 80.7 | 89.4 | 89.6 | 88.9 | 47.8 | 34.3 | – | – | 68.2 | 75.1 |
| 1 KiB | 81.8 | 91.9 | 95.2 | 86.8 | 51.8 | 39.1 | 21.1 | 20.3 | 79.9 | 78.8 |
| 2 KiB | 84.2 | 95.4 | 90.7 | 93.5 | 53.2 | 36.8 | – | – | 79.7 | 65.5 |
| 4 KiB | 88.5 | 89.6 | 99.2 | 94.9 | 53.0 | 38.2 | – | – | 84.4 | 82.0 |
| 8 KiB | 88.8 | 127.3 | 73.9 | 95.4 | 59.7 | 38.7 | – | – | 64.1 | 69.3 |
| 16 KiB | 92.7 | 100.0 | 79.4 | 99.8 | 101.8 | 43.3 | 31.5 | 31.7 | 108.0 | 108.3 |
| 32 KiB | 104.8 | 96.1 | 89.4 | 106.9 | 103.5 | 42.7 | – | – | 121.5 | 120.8 |
| 64 KiB | 2,766 | 181.9 | 265.9 | 181.1 | 135.4 | 54.1 | 63.9 | 64.6 | 212.5 | 219.5 |
| 128 KiB | 307.1 | 286.2 | 235.1 | 285.9 | 228.2 | 72.2 | – | – | 302.6 | 319.1 |
| 256 KiB | 544.9 | 502.8 | 470.1 | 544.6 | 443.8 | 317.0 | – | – | 609.6 | 608.6 |
| 512 KiB | 830.6 | 845.7 | 634.3 | 1,071 | 932.0 | 603.0 | – | – | 1,046 | 1,005 |
| 1 MiB | 1,940 | 1,551 | 1,718 | 2,425 | 1,935 | 1,048 | 1,094 | 1,091 | 3,064 | 2,102 |

In this table the runs of a cell differed by 10 % (median over the cells), 2257 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp | rustorb shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb→cyclonedds udp | cyclonedds→rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 37.5 | 33.9 | 56.2 | 58.1 | 384.4 | 383.4 | 37.3 | 54.9 |
| 256 B | 293.1 | 292.0 | 384.7 | 389.9 | 2,058 | 1,989 | 294.4 | 401.2 |
| 1 KiB | 1,181 | 1,089 | 1,505 | 1,535 | 5,595 | 5,679 | 1,108 | 1,496 |
| 4 KiB | 4,344 | 4,472 | 4,820 | 4,618 | 9,373 | 9,350 | 4,281 | 5,073 |
| 16 KiB | 14,159 | 14,849 | 8,253 | 8,503 | 9,386 | 8,979 | 13,778 | 10,967 |
| 64 KiB | 13,302 | 13,967 | 13,009 | 13,046 | 13,388 | 13,068 | 13,440 | 13,248 |
| 256 KiB | 15,339 | 16,280 | 13,572 | 13,431 | 12,771 | 12,794 | 15,405 | 13,848 |
| 1 MiB | 15,643 | 13,439 | 14,913 | 14,950 | 11,120 | 10,704 | 15,427 | 10,815 |

In this table the runs of a cell differed by 5 % (median over the cells), 27 % at most.

### Latency, best-effort: round trip, median (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 36.6 | 41.0 | 27.8 | 40.9 | 30.7 | 26.1 | 10.2 | 10.2 | 36.6 | 37.9 |
| 64 B | 36.7 | 37.5 | 28.1 | 28.7 | 29.0 | 24.8 | – | – | 33.5 | 37.7 |
| 128 B | 37.3 | 42.4 | 30.1 | 29.2 | 33.4 | 26.1 | – | – | 37.5 | 38.1 |
| 256 B | 41.9 | 41.4 | 28.5 | 28.8 | 34.5 | 27.0 | – | – | 38.6 | 40.0 |
| 512 B | 41.1 | 39.4 | 29.0 | 29.9 | 35.1 | 26.7 | – | – | 37.1 | 38.7 |
| 1 KiB | 42.5 | 41.1 | 28.7 | 29.9 | 34.1 | 27.3 | 11.1 | 10.8 | 38.8 | 39.6 |
| 2 KiB | 43.3 | 38.8 | 30.3 | 30.1 | 33.1 | 27.3 | – | – | 38.4 | 40.7 |
| 4 KiB | 44.7 | 40.1 | 31.5 | 30.8 | 36.3 | 27.8 | – | – | 37.0 | 42.0 |
| 8 KiB | 47.7 | 44.6 | 33.9 | 32.3 | 41.6 | 28.2 | – | – | 44.7 | 41.1 |
| 16 KiB | 51.2 | 48.3 | 37.9 | 35.9 | 55.3 | 30.2 | 15.3 | 15.8 | 51.0 | 51.0 |
| 32 KiB | 57.4 | 52.7 | 45.8 | 41.6 | 62.0 | 33.9 | – | – | 59.0 | 61.6 |
| 64 KiB | 111.4 | 115.4 | 119.5 | 110.6 | 99.7 | 40.3 | 38.9 | 39.1 | 98.1 | 97.7 |
| 128 KiB | 241.1 | 237.8 | 150.5 | 178.6 | 159.6 | 51.3 | – | – | 173.7 | 233.1 |
| 256 KiB | 372.7 | 380.6 | 363.2 | 475.3 | 347.2 | 249.9 | – | – | 347.7 | 341.2 |
| 512 KiB | 644.6 | 679.6 | 534.7 | 902.6 | 621.3 | 496.9 | – | – | 631.0 | 638.8 |
| 1 MiB | 1,245 | 1,316 | 1,141 | 1,256 | 2,100 | 984.0 | 738.9 | 739.4 | 1,944 | 1,235 |

In this table the runs of a cell differed by 9 % (median over the cells), 56 % at most.

### Latency, best-effort: round trip, 99th percentile (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 61.4 | 56.2 | 52.2 | 56.4 | 44.7 | 41.3 | 19.3 | 19.1 | 54.5 | 53.2 |
| 64 B | 56.4 | 53.9 | 58.8 | 55.0 | 47.2 | 40.5 | – | – | 51.1 | 53.3 |
| 128 B | 61.8 | 60.3 | 66.4 | 42.6 | 48.6 | 33.6 | – | – | 55.2 | 54.7 |
| 256 B | 59.5 | 57.4 | 52.3 | 44.0 | 51.1 | 39.9 | – | – | 55.3 | 56.1 |
| 512 B | 55.0 | 62.5 | 63.3 | 44.5 | 49.9 | 38.2 | – | – | 50.0 | 51.4 |
| 1 KiB | 62.6 | 62.6 | 52.4 | 44.2 | 49.8 | 40.6 | 20.4 | 20.2 | 54.9 | 58.8 |
| 2 KiB | 62.3 | 57.3 | 63.4 | 56.2 | 51.8 | 39.2 | – | – | 50.4 | 59.6 |
| 4 KiB | 62.7 | 58.0 | 69.1 | 58.8 | 52.4 | 41.6 | – | – | 52.6 | 55.7 |
| 8 KiB | 68.0 | 63.8 | 56.0 | 56.5 | 55.9 | 39.2 | – | – | 56.2 | 57.8 |
| 16 KiB | 71.7 | 62.7 | 59.1 | 63.3 | 99.1 | 42.9 | 29.3 | 30.5 | 87.1 | 105.8 |
| 32 KiB | 82.1 | 78.3 | 59.3 | 56.7 | 103.7 | 47.2 | – | – | 112.3 | 151.9 |
| 64 KiB | 211.8 | 167.1 | 224.6 | 162.4 | 138.5 | 55.9 | 60.3 | 59.5 | 147.2 | 139.8 |
| 128 KiB | 332.1 | 315.1 | 223.6 | 247.0 | 217.0 | 70.8 | – | – | 239.0 | 301.8 |
| 256 KiB | 503.8 | 484.2 | 445.6 | 569.8 | 444.3 | 317.7 | – | – | 446.6 | 455.0 |
| 512 KiB | 799.5 | 813.2 | 660.8 | 1,077 | 778.0 | 591.7 | – | – | 764.1 | 783.0 |
| 1 MiB | 1,559 | 1,589 | 1,946 | 1,663 | 2,563 | 1,042 | 1,069 | 1,068 | 2,487 | 1,580 |

In this table the runs of a cell differed by 11 % (median over the cells), 471 % at most.

### Throughput, best-effort (Mbit/s of payload received)

| size | rustorb udp | rustorb shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb→cyclonedds udp | cyclonedds→rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 48.3 | 38.4 | 42.6 | 35.1 | 395.4 | 392.5 | 44.2 | 41.0 |
| 256 B | 388.1 | 340.7 | 321.7 | 264.2 | 3,151 | 3,130 | 349.1 | 327.7 |
| 1 KiB | 1,416 | 1,287 | 1,275 | 1,019 | 8,233 | 8,110 | 1,368 | 1,255 |
| 4 KiB | 4,734 | 4,957 | 4,695 | 3,808 | 13,075 | 13,182 | 5,055 | 4,552 |
| 16 KiB | 15,710 | 16,856 | 9,979 | 8,214 | 12,034 | 12,441 | 16,109 | 10,244 |
| 64 KiB | 14,344 | 14,486 | 16,615 | 14,416 | 17,944 | 18,257 | 13,954 | 16,863 |
| 256 KiB | 7,510 | 7,504 | 17,820 | 15,645 | 19,148 | 19,203 | 7,305 | 17,072 |
| 1 MiB | 16,341 | 16,890 | 18,740 | 16,074 | 15,129 | 14,475 | 15,828 | 19,282 |

In this table the runs of a cell differed by 3 % (median over the cells), 16 % at most.

Samples lost, best-effort:

| size | rustorb udp | rustorb shm | cyclonedds udp | cyclonedds shm | cyclonedds-ddsperf udp | cyclonedds-ddsperf shm | rustorb→cyclonedds udp | cyclonedds→rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 0 | 0 | 0 | 0 | 2771902 | 2806446 | 0 | 0 |
| 256 B | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 1 KiB | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 4 KiB | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 16 KiB | 0 | 0 | 0 | 0 | 0 | 0 | 2377 | 0 |
| 64 KiB | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 256 KiB | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1054 |
| 1 MiB | 0 | 0 | 0 | 0 | 3024 | 3674 | 0 | 0 |

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds shm best-effort | 48.3 | 60.2 | 18.8 | 16.6 |
| cyclonedds shm reliable | 48.2 | 59.4 | 18.8 | 16.2 |
| cyclonedds udp best-effort | 56.8 | 59.0 | 15.8 | 14.0 |
| cyclonedds udp reliable | 57.8 | 58.5 | 16.4 | 15.2 |
| cyclonedds-ddsperf shm best-effort | 3.7 | 4.0 | 13.0 | 12.4 |
| cyclonedds-ddsperf shm reliable | 4.1 | 4.0 | 13.1 | 12.5 |
| cyclonedds-ddsperf udp best-effort | 3.7 | 4.1 | 11.1 | 10.3 |
| cyclonedds-ddsperf udp reliable | 4.1 | 4.1 | 11.1 | 10.3 |
| cyclonedds↔rustorb udp best-effort | 52.7 | 61.3 | 15.7 | 9.3 |
| cyclonedds↔rustorb udp reliable | 55.6 | 66.2 | 15.7 | 10.9 |
| rustorb shm best-effort | 58.6 | 61.4 | 18.0 | 17.9 |
| rustorb shm reliable | 61.1 | 63.2 | 18.0 | 17.9 |
| rustorb udp best-effort | 55.4 | 58.1 | 9.4 | 9.5 |
| rustorb udp reliable | 57.2 | 57.5 | 10.2 | 10.1 |
| rustorb-listener shm best-effort | 57.5 | 60.7 | 20.9 | 19.0 |
| rustorb-listener shm reliable | 57.0 | 60.2 | 22.5 | 19.5 |
| rustorb-listener udp best-effort | 57.2 | 57.2 | 13.9 | 10.7 |
| rustorb-listener udp reliable | 56.5 | 57.1 | 14.4 | 12.3 |
| rustorb↔cyclonedds udp best-effort | 59.0 | 56.2 | 10.1 | 14.0 |
| rustorb↔cyclonedds udp reliable | 64.3 | 58.8 | 11.1 | 14.1 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds shm best-effort | 5.9 | 7.9 | 12.5 | 10.8 |
| cyclonedds shm reliable | 6.0 | 5.5 | 11.9 | 11.3 |
| cyclonedds udp best-effort | 6.9 | 8.2 | 12.9 | 8.5 |
| cyclonedds udp reliable | 6.0 | 5.5 | 10.1 | 9.2 |
| cyclonedds-ddsperf shm best-effort | 5.8 | 8.9 | 11.6 | 10.8 |
| cyclonedds-ddsperf shm reliable | 4.1 | 6.2 | 11.6 | 12.4 |
| cyclonedds-ddsperf udp best-effort | 5.8 | 9.0 | 9.4 | 8.7 |
| cyclonedds-ddsperf udp reliable | 4.3 | 8.0 | 9.4 | 10.2 |
| cyclonedds→rustorb udp best-effort | 7.6 | 8.0 | 6.5 | 8.5 |
| cyclonedds→rustorb udp reliable | 8.1 | 6.1 | 5.9 | 9.2 |
| rustorb shm best-effort | 6.9 | 6.0 | 9.5 | 9.2 |
| rustorb shm reliable | 7.1 | 6.6 | 12.4 | 17.2 |
| rustorb udp best-effort | 7.3 | 6.0 | 7.1 | 5.4 |
| rustorb udp reliable | 7.3 | 6.7 | 6.1 | 10.8 |
| rustorb→cyclonedds udp best-effort | 7.7 | 6.0 | 12.3 | 5.3 |
| rustorb→cyclonedds udp reliable | 7.3 | 6.6 | 11.3 | 11.1 |
