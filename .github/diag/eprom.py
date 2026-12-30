"""A made-up 2 MB image that passes for an FS1R EPROM: readable names, nothing else."""
import sys
d = bytearray(1 << 21)
for i in range(384):
    d[0xA000 + i * 400:][:0]
    at = 0xA000 + i * 400
    d[at:at + 12] = f"Perf {i:<7}".encode()
open(sys.argv[1], "wb").write(d)
