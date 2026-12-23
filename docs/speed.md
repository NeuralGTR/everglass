# How fast it is

Measured on 2026-12-23 on an Apple M4 with 16 GB, macOS 27.3, Rust release builds with `opt-level = 3`. Everglass is measured beside [Rune](https://github.com/anomalyco/rune) at commit `4762d04` and [GPUI](https://crates.io/crates/gpui) 0.3.0. Bold is the best of a row. One machine and a few scenes are not the whole truth: measure what your own app does.

## One frame

The app's state changes, its view is made, laid out, and turned into the list of what to draw. No window and no graphics card. 1000 by 700 points at scale 2, the fonts each framework brings, 60 frames to warm up, then the middle of 300. The programs ran in turns, four rounds; the middle ones differed by at most 0.02 ms, on a machine that did other work too.

| Scene | Everglass | Rune |
| --- | --- | --- |
| 48 cards with a title, a badge and three sentences; one badge changes | **0.11 ms** | 0.12 ms |
| A list of 50,000 rows, scrolled by 40 points, and every row in sight changes | **0.09 ms** | 0.22 ms |
| 1,000 rows that are all built; one changes | 0.90 ms | **0.41 ms** |
| The same rows, where the app says which didn't change: `keep` here, `memo` in Rune | **0.32 ms** | 0.34 ms |
| A letter typed at the end of 48 paragraphs in a field | **0.05 ms** | 0.10 ms |
| 48 paragraphs that get another width | **0.15 ms** | 0.17 ms |

A screen with 120 frames a second leaves 8.3 ms for each. The cards, the kept rows and the other width are so close that another machine may turn them around.

Where Everglass is slower: every element is built and compared again on each change, about a microsecond for a small row. [`keep`](guide/state.md#a-thousand-parts-of-which-one-changes) leaves alone what didn't change, and `list` makes only the rows in sight.

Rune's list is told that the order of its rows stays, [as it advises](https://github.com/anomalyco/rune/blob/4762d047af43629891502c215ed64cdec85bec95/perf/streaming-commit.md).

GPUI isn't in this table: it has no public way to run the same step alone.

## A window

The 48 cards in a window, started from the shell. The time is from the start of the process until the system lists its window as on the screen, the middle of seven starts, in the best of three rounds. It does not say when the first picture was in it: Everglass shows its window once the first picture is drawn. Memory is what `footprint` says after eleven seconds, in the same three rounds.

| | Everglass | Rune | GPUI |
| --- | --- | --- | --- |
| Until the window is there | 149 ms | **96 ms** | 126 ms |
| Memory | 49 to 50 MB | 49 MB | **39 to 40 MB** |
| Processor at rest | none | none | none |
| Size of the program, stripped | 16.9 MB | 40.8 MB | **8.4 MB** |

The machine was busy, and starts are what that disturbs most: on a quieter one the day before they took 118, 93 and 119 ms. An earlier version of this page gave Everglass 28 MB. That could not be measured again, not even with the program of that day, so it was wrong to compare it.

Each with its default features and the same build settings. Rune's program includes parts that Everglass doesn't have, and it documents [a smaller build](https://github.com/anomalyco/rune/blob/4762d047af43629891502c215ed64cdec85bec95/scripts/build-release-lean.sh) that was not measured. About 3 MB of Everglass are the dictionaries that find words in Chinese, Japanese, Thai, Khmer, Lao and Burmese. An app from `everglass new` is built with `lto` and one unit, which takes this program to 14.1 MB.

## Do it again

```bash
cargo run --release -p bench
cargo run --release -p bench -- window
```

[`examples/bench`](../examples/bench/src/main.rs) holds the scenes. The same ones were written for the others with their public API; their code is not in this repository.
