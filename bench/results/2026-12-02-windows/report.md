Run: `2026-12-02-windows`
on AMD Ryzen 7 260 w/ Radeon 780M Graphics (16 CPUs), Windows-11-10.0.26300-SP0; rustorb-dds 7b1d23a; rustorb 0.4.0, rustorb-listener 0.4.0.
Warm-up 1.0 s, 5.0 s measured, median of 3 runs.

### Latency, reliable: round trip, median (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | rustorb-listener loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 40.5 | 38.3 | 26.0 | 24.7 | 33.1 | 34.6 | 10.7 | 38.0 | 38.3 |
| 64 B | 40.9 | 39.0 | 26.1 | 24.8 | 33.6 | 35.4 | – | 39.0 | 39.2 |
| 128 B | 41.2 | 39.1 | 26.4 | 24.8 | 33.6 | 35.3 | – | 38.8 | 39.3 |
| 256 B | 41.3 | 39.2 | 26.4 | 25.0 | 33.7 | 36.8 | – | 39.2 | 39.7 |
| 512 B | 41.8 | 39.2 | 26.5 | 25.1 | 34.1 | 36.0 | – | 39.5 | 39.8 |
| 1 KiB | 41.8 | 39.5 | 26.6 | 25.3 | 33.9 | 36.8 | 11.1 | 39.6 | 40.0 |
| 2 KiB | 42.0 | 40.0 | 26.9 | 25.3 | 34.1 | 37.4 | – | 39.9 | 40.6 |
| 4 KiB | 43.2 | 40.2 | 28.0 | 26.1 | 34.3 | 38.3 | – | 40.7 | 41.4 |
| 8 KiB | 45.4 | 41.9 | 29.7 | 27.1 | 34.5 | 40.1 | – | 42.6 | 43.6 |
| 16 KiB | 50.3 | 44.4 | 34.0 | 29.9 | 34.6 | 53.0 | 18.1 | 57.7 | 57.2 |
| 32 KiB | 56.9 | 47.4 | 40.4 | 33.4 | 34.7 | 73.3 | – | 70.3 | 70.6 |
| 64 KiB | 129.9 | 132.9 | 105.0 | 124.9 | 34.6 | 124.4 | 41.8 | 137.4 | 136.0 |
| 128 KiB | 223.2 | 222.3 | 201.8 | 197.6 | 34.7 | 223.8 | – | 242.4 | 238.5 |
| 256 KiB | 358.5 | 384.6 | 347.3 | 381.2 | 34.8 | 417.1 | – | 443.4 | 446.0 |
| 512 KiB | 692.1 | 924.7 | 676.9 | 738.9 | 35.3 | 648.2 | – | 743.1 | 760.2 |
| 1 MiB | 2,278 | 2,312 | 2,242 | 2,290 | lost | 2,382 | 1,122 | 2,691 | 2,231 |

In this table the runs of a cell differed by 2 % (median over the cells), 40 % at most.

### Latency, reliable: round trip, 99th percentile (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | rustorb-listener loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 59.5 | 53.5 | 38.1 | 46.5 | 56.2 | 47.7 | 13.7 | 47.8 | 48.8 |
| 64 B | 58.6 | 55.4 | 38.1 | 46.3 | 62.7 | 50.6 | – | 54.1 | 50.0 |
| 128 B | 59.1 | 57.0 | 39.8 | 44.9 | 57.5 | 53.0 | – | 53.4 | 51.4 |
| 256 B | 70.0 | 56.2 | 36.7 | 40.7 | 57.1 | 49.8 | – | 53.1 | 52.6 |
| 512 B | 61.3 | 60.2 | 38.1 | 42.4 | 55.9 | 48.2 | – | 53.8 | 55.0 |
| 1 KiB | 60.1 | 56.3 | 38.2 | 47.3 | 59.3 | 50.4 | 14.9 | 60.0 | 52.1 |
| 2 KiB | 58.2 | 62.4 | 38.0 | 44.0 | 51.5 | 51.0 | – | 55.0 | 53.3 |
| 4 KiB | 60.2 | 61.0 | 42.8 | 47.8 | 53.8 | 49.7 | – | 54.1 | 55.7 |
| 8 KiB | 65.7 | 62.5 | 44.4 | 43.0 | 58.9 | 55.6 | – | 56.9 | 57.9 |
| 16 KiB | 85.3 | 64.5 | 47.6 | 51.6 | 58.0 | 118.9 | 50.6 | 83.0 | 84.6 |
| 32 KiB | 94.2 | 75.2 | 60.6 | 57.5 | 56.9 | 159.6 | – | 98.3 | 107.6 |
| 64 KiB | 228.5 | 258.8 | 203.5 | 248.3 | 57.2 | 228.0 | 127.8 | 319.6 | 240.4 |
| 128 KiB | 384.4 | 419.5 | 469.9 | 390.8 | 57.5 | 483.1 | – | 570.4 | 407.6 |
| 256 KiB | 711.4 | 754.0 | 795.9 | 789.9 | 55.3 | 802.6 | – | 983.7 | 854.4 |
| 512 KiB | 1,349 | 1,650 | 1,438 | 1,544 | 58.3 | 1,246 | – | 1,659 | 1,430 |
| 1 MiB | 2,830 | 2,934 | 3,069 | 3,038 | lost | 2,896 | 1,375 | 3,477 | 2,830 |

In this table the runs of a cell differed by 12 % (median over the cells), 75 % at most.

### Throughput, reliable (Mbit/s of payload received)

| size | rustorb udp | rustorb shm | rustorb loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb→cyclonedds udp | cyclonedds→rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 38.8 | 37.6 | 35.5 | 56.3 | 603.2 | 39.8 | 53.0 |
| 256 B | 297.2 | 296.5 | 289.8 | 380.5 | 3,070 | 315.2 | 361.6 |
| 1 KiB | 1,210 | 1,175 | 1,161 | 1,339 | 7,514 | 1,242 | 1,315 |
| 4 KiB | 4,481 | 4,593 | 4,663 | 5,174 | 10,640 | 4,604 | 5,202 |
| 16 KiB | 10,618 | 12,166 | 18,728 | 8,293 | 8,173 | 11,050 | 8,390 |
| 64 KiB | 11,447 | 12,442 | 74,722 | 11,876 | 11,584 | 9,261 | 10,906 |
| 256 KiB | 12,509 | 14,967 | 298,228 | 12,453 | 11,964 | 10,608 | 11,030 |
| 1 MiB | 11,179 | 11,811 | – | 10,803 | 8,410 | 9,283 | 9,810 |

In this table the runs of a cell differed by 2 % (median over the cells), 32 % at most.

### Latency, best-effort: round trip, median (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | rustorb-listener loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 39.3 | 36.8 | 25.5 | 23.8 | 30.3 | 34.0 | 10.6 | 37.3 | 37.6 |
| 64 B | 40.2 | 37.3 | 25.4 | 23.5 | 30.5 | 34.9 | – | 37.9 | 38.2 |
| 128 B | 40.0 | 37.4 | 25.7 | 23.7 | 30.6 | 34.8 | – | 38.2 | 38.3 |
| 256 B | 40.2 | 37.6 | 25.6 | 24.1 | 30.7 | 35.4 | – | 38.6 | 38.7 |
| 512 B | 40.3 | 37.9 | 25.7 | 23.8 | 30.9 | 35.4 | – | 38.5 | 38.7 |
| 1 KiB | 40.6 | 38.1 | 26.0 | 24.3 | 30.9 | 35.9 | 10.8 | 38.7 | 39.0 |
| 2 KiB | 41.1 | 38.5 | 26.3 | 24.2 | 31.2 | 36.6 | – | 39.1 | 39.5 |
| 4 KiB | 41.9 | 38.9 | 27.0 | 24.7 | 31.1 | 37.8 | – | 40.0 | 40.5 |
| 8 KiB | 43.8 | 39.9 | 29.0 | 25.6 | 31.2 | 39.3 | – | 42.0 | 42.4 |
| 16 KiB | 48.1 | 43.0 | 33.4 | 28.7 | 31.4 | 51.8 | 17.5 | 48.5 | 49.2 |
| 32 KiB | 54.3 | 46.1 | 39.5 | 31.7 | 31.4 | 71.0 | – | 62.2 | 69.9 |
| 64 KiB | 147.5 | 117.0 | 123.7 | 102.0 | 31.7 | 118.2 | 40.6 | 110.4 | 139.3 |
| 128 KiB | 208.0 | 219.0 | 198.0 | 198.3 | 31.9 | 237.2 | – | 194.9 | 207.2 |
| 256 KiB | 340.5 | 407.1 | 338.7 | 349.4 | 31.7 | 390.1 | – | 332.2 | 418.8 |
| 512 KiB | 739.8 | 820.5 | 645.6 | 762.1 | 31.7 | 900.8 | – | 972.7 | 623.4 |
| 1 MiB | 1,857 | 2,307 | 1,860 | 2,271 | lost | 2,391 | 797.8 | 1,859 | 1,873 |

In this table the runs of a cell differed by 1 % (median over the cells), 29 % at most.

### Latency, best-effort: round trip, 99th percentile (µs)

| size | rustorb udp | rustorb shm | rustorb-listener udp | rustorb-listener shm | rustorb-listener loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb↔cyclonedds udp | cyclonedds↔rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 50.6 | 51.7 | 37.5 | 34.3 | 42.5 | 41.9 | 12.8 | 48.9 | 49.5 |
| 64 B | 55.3 | 54.5 | 35.6 | 34.6 | 42.2 | 47.3 | – | 49.3 | 52.7 |
| 128 B | 55.5 | 50.9 | 35.9 | 33.0 | 41.8 | 45.4 | – | 48.9 | 51.5 |
| 256 B | 57.3 | 50.2 | 38.6 | 34.7 | 42.0 | 51.8 | – | 53.4 | 51.1 |
| 512 B | 56.1 | 57.3 | 37.2 | 37.2 | 44.7 | 45.9 | – | 50.4 | 50.5 |
| 1 KiB | 54.2 | 51.7 | 38.0 | 36.2 | 42.5 | 46.0 | 12.8 | 52.6 | 50.0 |
| 2 KiB | 58.7 | 55.8 | 37.9 | 34.3 | 45.5 | 47.2 | – | 51.2 | 52.6 |
| 4 KiB | 56.6 | 57.8 | 42.3 | 37.0 | 44.1 | 48.3 | – | 61.7 | 56.5 |
| 8 KiB | 59.5 | 58.4 | 42.9 | 38.1 | 43.0 | 50.9 | – | 57.2 | 55.6 |
| 16 KiB | 66.5 | 67.2 | 51.0 | 41.5 | 42.5 | 118.1 | 50.8 | 73.6 | 65.9 |
| 32 KiB | 77.8 | 64.4 | 57.5 | 49.7 | 43.5 | 157.8 | – | 91.8 | 99.2 |
| 64 KiB | 228.3 | 221.1 | 228.1 | 212.0 | 42.3 | 227.2 | 125.4 | 231.4 | 234.6 |
| 128 KiB | 354.3 | 402.4 | 438.7 | 373.7 | 43.7 | 472.2 | – | 428.9 | 392.1 |
| 256 KiB | 710.3 | 791.8 | 771.9 | 690.7 | 44.7 | 783.7 | – | 703.0 | 811.7 |
| 512 KiB | 1,440 | 1,642 | 1,454 | 1,460 | 43.7 | 1,463 | – | 1,654 | 1,293 |
| 1 MiB | 2,891 | 2,957 | 2,978 | 2,974 | lost | 2,675 | 1,372 | 2,613 | 2,605 |

In this table the runs of a cell differed by 9 % (median over the cells), 72 % at most.

### Throughput, best-effort (Mbit/s of payload received)

| size | rustorb udp | rustorb shm | rustorb loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb→cyclonedds udp | cyclonedds→rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 41.8 | 41.9 | 40.5 | 35.9 | 600.6 | 45.4 | 32.9 |
| 256 B | 332.5 | 330.1 | 322.8 | 306.8 | 4,174 | 360.5 | 266.1 |
| 1 KiB | 1,311 | 1,323 | 1,290 | 1,282 | 10,619 | 1,413 | 1,075 |
| 4 KiB | 4,848 | 5,171 | 5,191 | 4,373 | 13,325 | 5,168 | 4,328 |
| 16 KiB | 15,024 | 17,581 | 20,660 | 8,770 | 11,416 | 15,085 | 8,086 |
| 64 KiB | 12,528 | 14,533 | 82,941 | 13,817 | 15,441 | 12,500 | 15,359 |
| 256 KiB | 13,406 | 15,875 | 330,479 | 15,794 | 14,903 | 13,851 | 15,670 |
| 1 MiB | 11,251 | 11,766 | – | 12,875 | 12,449 | 10,492 | 13,249 |

In this table the runs of a cell differed by 2 % (median over the cells), 36 % at most.

Samples lost, best-effort:

| size | rustorb udp | rustorb shm | rustorb loan | cyclonedds udp | cyclonedds-ddsperf udp | rustorb→cyclonedds udp | cyclonedds→rustorb udp |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 32 B | 0 | 0 | 89 | 0 | 11269853 | 0 | 0 |
| 256 B | 0 | 0 | 166 | 0 | 3071467 | 0 | 0 |
| 1 KiB | 0 | 0 | 77 | 0 | 162630 | 0 | 0 |
| 4 KiB | 0 | 0 | 141 | 36 | 1905 | 0 | 0 |
| 16 KiB | 0 | 0 | 108 | 4983 | 19847 | 1948 | 0 |
| 64 KiB | 0 | 0 | 91 | 19318 | 15501 | 10491 | 0 |
| 256 KiB | 0 | 0 | 200 | 4222 | 7569 | 2312 | 0 |
| 1 MiB | 0 | 0 | – | 465 | 1416 | 531 | 0 |

### CPU time and memory, latency runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp best-effort | 59.8 | 58.9 | 14.1 | 12.9 |
| cyclonedds udp reliable | 60.2 | 57.8 | 15.1 | 15.5 |
| cyclonedds-ddsperf udp best-effort | 3.8 | 3.8 | 10.8 | 10.7 |
| cyclonedds-ddsperf udp reliable | 4.1 | 3.5 | 10.8 | 10.6 |
| cyclonedds↔rustorb udp best-effort | 59.6 | 55.5 | 14.2 | 12.6 |
| cyclonedds↔rustorb udp reliable | 67.5 | 61.5 | 14.0 | 14.4 |
| rustorb shm best-effort | 57.6 | 58.4 | 20.3 | 20.2 |
| rustorb shm reliable | 61.6 | 60.8 | 20.6 | 20.5 |
| rustorb udp best-effort | 57.5 | 55.5 | 12.2 | 12.4 |
| rustorb udp reliable | 59.9 | 59.7 | 12.9 | 12.9 |
| rustorb-listener loan best-effort | 43.2 | 45.0 | 21.7 | 22.8 |
| rustorb-listener loan reliable | 44.2 | 46.0 | 22.1 | 22.8 |
| rustorb-listener shm best-effort | 55.2 | 56.3 | 20.4 | 20.3 |
| rustorb-listener shm reliable | 56.8 | 57.2 | 21.4 | 21.3 |
| rustorb-listener udp best-effort | 55.0 | 53.0 | 12.4 | 12.5 |
| rustorb-listener udp reliable | 57.8 | 53.7 | 13.9 | 13.9 |
| rustorb↔cyclonedds udp best-effort | 56.6 | 60.1 | 12.5 | 12.9 |
| rustorb↔cyclonedds udp reliable | 63.2 | 64.6 | 13.8 | 14.0 |

### CPU time and memory, throughput runs

| case | CPU s (measuring side) | CPU s (other side) | max RSS MiB (measuring) | max RSS MiB (other) |
|---|---:|---:|---:|---:|
| cyclonedds udp best-effort | 6.9 | 8.0 | 10.7 | 11.8 |
| cyclonedds udp reliable | 7.2 | 5.6 | 10.9 | 10.8 |
| cyclonedds-ddsperf udp best-effort | 6.6 | 9.1 | 10.4 | 10.1 |
| cyclonedds-ddsperf udp reliable | 5.3 | 8.4 | 10.4 | 11.7 |
| cyclonedds→rustorb udp best-effort | 6.0 | 7.9 | 6.9 | 11.7 |
| cyclonedds→rustorb udp reliable | 7.3 | 6.9 | 7.2 | 10.8 |
| rustorb loan best-effort | 8.1 | 6.0 | 11.0 | 10.8 |
| rustorb loan reliable | 8.1 | 6.3 | 14.9 | 21.4 |
| rustorb shm best-effort | 8.1 | 6.0 | 12.2 | 10.6 |
| rustorb shm reliable | 8.0 | 6.4 | 14.6 | 21.1 |
| rustorb udp best-effort | 6.1 | 6.0 | 7.3 | 6.6 |
| rustorb udp reliable | 6.4 | 6.4 | 7.2 | 13.9 |
| rustorb→cyclonedds udp best-effort | 7.2 | 6.0 | 16.0 | 6.6 |
| rustorb→cyclonedds udp reliable | 7.4 | 6.3 | 26.5 | 14.5 |
