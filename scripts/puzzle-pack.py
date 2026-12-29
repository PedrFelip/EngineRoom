"""Reduce a decompressed Lichess CC0 CSV on stdin to the offline selection."""
import csv
import sys
from collections import Counter

bins = Counter()
writer = csv.DictWriter(sys.stdout, "PuzzleId FEN Moves Rating Themes".split(),
                        extrasaction="ignore", lineterminator="\n")
writer.writeheader()
total = 0
for puzzle in csv.DictReader(sys.stdin):
    bucket = int(puzzle["Rating"]) // 100
    if int(puzzle["Popularity"]) < 85 or bins[bucket] >= 10000:
        continue
    writer.writerow(puzzle)
    bins[bucket] += 1
    total += 1
    if total == 100000:
        break
if total != 100000:
    raise SystemExit("Incomplete puzzle pack")
print(sorted(bins.items()), file=sys.stderr)
