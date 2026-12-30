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

## Things that move

The same 48 cards in a window in front, on the screen's 120 frames a second, measured on 2026-12-24 while no one used the machine. A box springs from side to side, or a drawer with a shadow and twelve paragraphs slides in and out, and turns around every 0.35 seconds, so that something is seen to move all the time. Apple's Metal HUD writes down when each frame came, the same way for each framework. About ten seconds each; the first 40 frames and the last 20 are left out.

| Scene | | Everglass | Rune | GPUI |
| --- | --- | --- | --- | --- |
| A box that springs | frames missed | 3 of 1,119 | 4 of 1,120 | 3 of 1,119 |
| | slowest 1% of frames | 8.3 ms | 8.3 ms | 8.3 ms |
| | graphics card, a frame | 2.5 ms | 1.3 ms | **0.5 ms** |
| | processor, all in all | 3.5 s | **1.3 s** | 1.7 s |
| A drawer | frames missed | 4 of 1,218 | 4 of 1,214 | **0 of 1,116** |
| | slowest 1% of frames | 8.3 ms | 8.3 ms | 8.3 ms |
| | graphics card, a frame | 2.7 ms | 1.6 ms | **0.5 ms** |
| | processor, all in all | 5.0 s | **3.4 s** | **3.4 s** |
| A list of 50,000 rows, turned by a wheel for eight seconds | frames missed | **0 of 822** | **0 of 822** | 3 of 531 |
| | slowest 1% of frames | 8.3 ms | 8.3 ms | 8.3 ms |
| | graphics card, a frame | 1.2 ms | **0.3 ms** | **0.3 ms** |
| | processor, all in all | 1.8 s | 1.9 s | 1.3 s |

GPUI drew fewer frames of the list than the others for the same turns of the wheel, so its processor time can't be compared there. Letters typed by a program were measured as well, but came too unevenly to say who shows them sooner.

To the eye they are the same: a few frames in a thousand are missed at most, and which of them misses one more is chance. But **Everglass works harder for it**: it takes the graphics card nearly two to five times as long, and the processor one and a half to nearly three times where things move by themselves. That costs battery. The processor's time includes the start of the program. It was measured once, so small differences say little.

On 2026-12-25 one reason was found: Apple's cards take all of what is drawn on into their own memory and put it back, so a small part of a window cost nearly as much as a large one. Now the part is drawn on its own and put in its place. Without a window, the springing box at 2048 by 1408 pixels, old and new in turns, three rounds, the middle of 390 frames: from handing over a frame until the card is done went from 0.58 to 0.40 ms, of which about 0.3 are the way there and back, and the processor's part from 0.21 to 0.18 ms. The table above is from before that. It was not measured again, as it needs a machine that no one uses: the card changes its speed with what else is going on, and the same frame shows as 0.7 or as 2.6 ms.

The same day a second reason was found. When two small things changed far apart, all that is between them was drawn as well, mostly the whole window. Now up to four parts are drawn, each on its own. And a whole frame between small ones, such as a chat that gets another line, no longer makes the next one whole too. Measured without a window at 2048 by 1408 pixels: a dot pulses in a list at the side while an answer is written at the bottom of a chat. From handing over a frame until the card is done, old and new in turns, four rounds, the middle of 399 frames:

| | Before | now |
| --- | --- | --- |
| Only the dot and the answer change | 2.6 to 3.3 ms | **1.4 to 1.6 ms** |
| Every tenth frame, all of the window changes too | 2.5 to 3.2 ms | **1.1 to 1.7 ms** |
| All of the window changes each time | 2.7 to 3.1 ms | 2.7 to 3.2 ms |

The machine was very busy with other work, so compare the columns and don't trust a single number. How it is in a window in front, and beside the others, was not measured again.

## Beside a program that keeps the graphics card busy

A language model on the same computer gives the card long work, piece after piece. Metal lets others in between two pieces, not in the middle of one, and has [no priority for a queue](https://developer.apple.com/documentation/metal/mtlcommandqueuedescriptor) that an app could set (read on 2026-12-31).

How often a frame waits depends on what it is made of. Measured on 2026-12-31 on the same Apple M4, beside pieces of 10 ms: a frame of one pass was done after 4 ms, one of six passes after 17 ms, and copying a texture as large as the window onto another took 20 ms alone. Copying small things from the processor cost nothing more.

Everglass draws a small change on its own and copies it to its place, and all of it onto the window. That is less work, but two copies. So a column that was scrolled, half as wide as its window, was slow beside a model. Since 2026-12-31 a change of more than 40% of the window is drawn with all of it, in one go: from there on, parts saved nothing that could be measured. And when two smaller ones in a row aren't done after 8 ms, all of the window is drawn for ten seconds, before parts are tried again.

A page of settings is scrolled in a window of 2560 by 1600 pixels, without a window in front, 120 times a second, with at most three frames on their way as in a window. Another program gives the card pieces of work of this length without a pause. It stands for a model; no real one was measured. Old and new in turns, 3.5 seconds each, the middle of three rounds:

| | Pieces of | Frames a second, before | now | Until the card is done, before | now | Longest that the app stood still, before | now |
| --- | --- | --- | --- | --- | --- | --- | --- |
| The page is half of the window | none | 120 | 111 | 3 ms | 4 ms | 0 ms | 1 ms |
| | 5 ms | 45 | **119** | 70 ms | **5 ms** | 34 ms | **4 ms** |
| | 10 ms | 36 | **119** | 86 ms | **5 ms** | 50 ms | **14 ms** |
| | 20 ms | 29 | **120** | 110 ms | **6 ms** | 67 ms | **9 ms** |
| The page is a third of it | none | 120 | 120 | 3 ms | 4 ms | 0 ms | 0 ms |
| | 5 ms | 59 | **120** | 53 ms | **4 ms** | 31 ms | **15 ms** |
| | 10 ms | 37 | **107** | 80 ms | **5 ms** | 47 ms | **41 ms** |
| | 20 ms | 33 | **118** | 89 ms | **5 ms** | 71 ms | **52 ms** |

Other programs began to work during the third round, which is why the row without any such work has 111: seven earlier pairs, in parts and as a whole on a quieter machine, had 119 to 120 both ways. The smaller page still stands still for a moment when parts are tried, at most once in ten seconds.

Giving the other program a lower priority with `taskpolicy` changed nothing. Glass takes more passes, so a window with much of it waits longer. Windows and Linux use the same rule, but it wasn't measured there, and neither was a window in front.

## The picture of another program

[`live_view`](guide/live.md) shows pictures that come as plain pixels. Each is written into a pipe, read, copied with its colours in another order, handed to the graphics card and drawn. Measured on 2026-12-25 without a window, 300 pictures, at most 60 a second, two rounds, on the same Apple M4 while it was busy with other work:

| | 2000 by 1400 pixels | 5120 by 2880 pixels |
| --- | --- | --- |
| Through the pipe and copied | 2.3 to 4.2 ms | 12.3 to 14.2 ms |
| of that, the copy with the colours | 0.5 to 1.1 ms | 3.0 to 4.1 ms |
| From there until the card is done | 3.1 to 4.4 ms | 12.4 to 13.6 ms |
| Processor for one picture, both ends of the pipe | 5 to 7 ms | 24 to 30 ms |
| Pictures a second, one step after the other | 60 | 27 to 33 |

So a window of a normal size keeps up, and takes about a third of one processor core for it. One that fills a large screen doesn't reach 60 pictures a second this way. What the other program needs to draw its picture and to get it out of the graphics card comes on top, and wasn't measured. Nor was a window in front.

From [memory that both programs and the graphics card share](guide/live.md#memory-that-both-programs-share) it is cheaper. Both ways were measured one after the other on the same day and the same M4 with macOS, now less busy, 300 pictures of the smaller size and 200 of the larger, two rounds:

| | 2000 by 1400, plain | shared | 5120 by 2880, plain | shared |
| --- | --- | --- | --- | --- |
| Until the picture is there | 4.0 to 4.1 ms | 2.1 to 2.2 ms | 10.2 ms | 5.6 to 6.8 ms |
| From there until the card is done | 4.5 to 4.6 ms | 1.7 to 1.8 ms | 9.4 ms | 5.8 to 6.9 ms |
| Processor for one picture | 6.5 ms | 1.7 ms | 17 ms | 4 to 5 ms |
| Pictures a second, one step after the other | 60 | 60 | 50 | 60 |

The processor's time is that of the whole measurement for each picture, with its start and with making the pictures it sends. Here too, no window was in front, and what the other program needs to draw wasn't measured. On Windows and Linux it wasn't measured at all.

## Without a graphics card

Some computers have none: virtual machines, some remote desktops, or a broken driver. A program of the system then acts as one, and drawing with it is slow. Everglass notices that and draws with the processor instead, so only the finished picture goes through that program. A window of 1024 by 704 pixels with text, a moving box and glass, on GitHub's machines on 2026-12-25, release build:

| | A whole frame before | now |
| --- | --- | --- |
| Windows, x64 | 1293 ms | 137 ms |
| Windows, arm64 | 2502 ms | 55 ms |
| Linux, x64 | 24 ms | 26 ms |

The first frame on Linux took 763 ms and takes 31 ms now. Since these were measured, only the part that changed is copied, which is faster still. It was measured once, on machines that others use too.

## Do it again

```bash
cargo run --release -p bench
cargo run --release -p bench -- window
MTL_HUD_ENABLED=1 MTL_HUD_LOG_ENABLED=1 cargo run --release -p bench -- motion spring
cargo test --release -p everglass-window --lib -- --ignored --nocapture the_cost_of_a_frame
PART=680 BESIDE=4x3 cargo test --release -p everglass-window --lib -- --ignored --nocapture the_wait_of_a_scrolled_frame
LIVE=5120x2880x300 cargo test --release -p everglass-window --lib -- --ignored --nocapture the_cost_of_a_live_picture
LIVE=5120x2880x200 cargo test --release -p everglass-window --lib --features shared -- --ignored --nocapture the_cost_of_a_shared_picture
```

The last four need no window. The one before them also knows `drawer`, `scroll` and `type`. The HUD is part of macOS. `PART` is how wide the page is, of 1280, and the other program is yours to start.

[`examples/bench`](../examples/bench/src/main.rs) holds the scenes. The same ones were written for the others with their public API; their code is not in this repository.
