# How fast it is

Measured on 2026-12-22 on an Apple M4 with 16 GB, macOS 27.3, Rust release builds with `opt-level = 3`. Everglass is measured beside [Rune](https://github.com/anomalyco/rune) at commit `4762d04` and [GPUI](https://crates.io/crates/gpui) 0.3.0. Bold is the best of a row. One machine and a few scenes are not the whole truth: measure what your own app does.

## One frame

The app's state changes, its view is made, laid out, and turned into the list of what to draw. No window and no graphics card. 1000 by 700 points at scale 2, the fonts each framework brings, 60 frames to warm up, then the middle of 300.

| Scene | Everglass | Rune |
| --- | --- | --- |
| 48 cards with a title, a badge and three sentences; one badge changes | 0.17 ms | **0.12 ms** |
| A list of 50,000 rows, scrolled by 40 points, and every row in sight changes | **0.10 ms** | 0.22 ms |
| 1,000 rows that are all built; one changes | 1.15 ms | **0.40 ms** |
| A letter typed at the end of 48 paragraphs in a field | 1.1 ms | **0.10 ms** |
| 48 paragraphs that get another width | **0.16 ms** | **0.16 ms** |

A screen with 120 frames a second leaves 8.3 ms for each.

Where Everglass is slower: a field shapes all of its text again for every letter, so a field with ten times the text takes ten times as long. For long texts there is `code`, which lays out only the lines in sight. And every element is built and compared again on each change; Rune keeps more between frames.

Rune's list is told that the order of its rows stays, [as it advises](https://github.com/anomalyco/rune/blob/4762d047af43629891502c215ed64cdec85bec95/perf/streaming-commit.md). Without that it took 1.1 ms.

GPUI isn't in this table: it has no public way to run the same step alone.

## A window

The 48 cards in a window, started from the shell. The time is from the start of the process until the system lists its window as on the screen, the middle of seven starts, in the best of three rounds. It does not say when the first picture was in it. Memory is what `footprint` says after eleven seconds.

| | Everglass | Rune | GPUI |
| --- | --- | --- | --- |
| Until the window is there | 118 ms | **93 ms** | 119 ms |
| Memory | **28 MB** | 47 to 57 MB | 38 to 46 MB |
| Processor at rest | none | none | none |
| Size of the program, stripped | 16.7 MB | 40.7 MB | **8.4 MB** |

Each with its default features. Rune's program includes parts that Everglass doesn't have, and it documents [a smaller build](https://github.com/anomalyco/rune/blob/4762d047af43629891502c215ed64cdec85bec95/scripts/build-release-lean.sh) that was not measured.

## Do it again

```bash
cargo run --release -p bench
cargo run --release -p bench -- window
```

[`examples/bench`](../examples/bench/src/main.rs) holds the scenes. The same ones were written for the others with their public API; their code is not in this repository.
