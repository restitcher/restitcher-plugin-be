# restitcher-plugin-be

Moves Embrilliance working files (`.be`) to other embroidery programs, and designs from other programs to Embrilliance. A plugin for [Restitcher](https://github.com/restitcher/restitcher).

> **No affiliation.** This is an independent project. It is not affiliated with, endorsed by or supported by BriTon Leap, the maker of Embrilliance, or
> any other company. Names and trademarks belong to their owners and are only used to say which files are meant.

For your own designs and for designs you may edit.

## Install

1. Download the file for your system from the [releases](https://github.com/restitcher/restitcher-plugin-be/releases): `windows-x64.exe`, `macos`, `linux-x64`
   or `linux-arm64`. If yours isn't there, build it (below).
2. Drop it on the Restitcher window and choose "Add it".

Without the app: `restitcher add-plugin FILE`, then `restitcher convert design.be design.svg`, or the other way around.

The downloads are not signed. `SHA256SUMS.txt` on the release page shows whether one arrived intact.

**To build it,** put the Restitcher sources next to this folder, in a folder called `restitcher`, and run `cargo build --release`. The program is then in
`target/release`.

## What comes over

- **Satins, fills and lines** as shapes you can edit and resize, in the order they are sewn, with threads, stops for applique and cuts.
- **Their settings from the file:** spacing, stitch length, angle, pull compensation, underlay, how often a line is sewn.
- **Worked out from the stitches in the file:** where a satin's outline is cut into its two sides, which end it starts at, and its directions if the lines
  drawn for them don't fit, how far stitches stop short of a crowded side, and the spacing where it isn't the one that is set. These are marked as guessed.
- **As their stitches,** which sew the same but can't be resized well: fills with bent rows, decorative lines, motifs, edges, lace, satins sewn lengthwise or over
  themselves, underlay that does more than its settings say (it cuts foam at the ends of letters, or holds lace together), and anything of a kind that isn't known.

Not kept, and Restitcher says so each time: patterns in satins and fills, spacing that changes along a satin, carved lines, pictures, and the words of a text (its
letters come as shapes).

**Letters that stay closed.** Publishers of fonts can mark their letters as not to be taken apart, and Embrilliance keeps that mark in every design made with them. Such
letters are left out, with a warning. If a design has nothing else, it isn't opened.

It doesn't open fonts. Only version 15 of the format is known; all samples, from 2017 to 2024, have it.

## What goes into a `.be` file

- **The shapes with their settings,** so they can be edited in the editions of Embrilliance that make stitches: satins (also along a line), fills with holes and lines, with
  spacing, stitch length, angle, pull compensation, underlay, start and end, threads and stops.
- **Finished stitches for them,** made by Restitcher. Not every edition can make its own, and without them there would be nothing to sew. They are plain
  and sound, but not stitch by stitch what Embrilliance would make of the same shapes.

A design stays where it was put on the hoop. Without a place of its own it is in the middle.

Some things are only in the stitches, because no setting for them is known: pull compensation in percent or different on both sides, a center line under a satin, spacing that
changes on the way, lines sewn three times or more. They get lost when Embrilliance makes the stitches anew. Restitcher says so when it writes the file. Text becomes shapes,
and fonts can't be written.

## How the files are read and written

A `.be` file is scrambled, but not locked: everything needed to read it is in the file itself, and no key or login is involved. [`FORMAT.md`](FORMAT.md) describes it,
and says for each setting how sure that is. The code is written from scratch, and nothing of Embrilliance or its manuals is in it. The samples are not in this repository:
the files for the tests are built in code.

## How well it does

Restitcher has a [bar for plugins](https://github.com/restitcher/restitcher/blob/main/docs/PLUGINS.md#the-bar): at least five different designs, sewn before
and after, have to pass `restitcher compare`. Tested in December 2026 with 56 free designs, converted to Ink/Stitch and compared with the stitches stored in the
files:

- **55 of 56 pass,** and all 17 that come over almost completely (at least 90% of the thread) as shapes.
- Over all designs, two thirds of the thread come over as shapes and one third as stitches. Patches with bent or patterned fills are at the low end.
- **The one that doesn't pass** has a bit less thread in small fills that the program sews denser than their setting.
- Thread length is between 0.94 and 1.06 times the original, 0.99 in the middle. Stitches: 0.85 to 1.07 times, 0.98 in the middle. Some designs get more trims.
- Also looked for: cloth that the original covers and the result doesn't. Over all 56 designs that is 3 mm² between shapes and 5 mm² at ends.

Some differences stay, because Ink/Stitch sews in its own way: a zigzag underlay goes there and back, twice as wide apart, instead of once; the rows of a fill are
parallel and not a zigzag; an open fill can show the thread that leads from one part to the next; lines with a width end square, not round.

The comparison is with the stitches in the working file. For four designs we also saved a stitch file with Embrilliance itself: the same stops, and every stitch in the
same place.

**Written files.** The same 56 designs were written as `.be`, read again and sewn again: all 56 pass the comparison with what was written, with 0.84 to 1.03 times the thread.
1404 of 1422 satins and 112 of 115 fills are still satins and fills; the others come back as their stitches. Sewn by Restitcher, 52 of the 56 pass the comparison
with the original (55 when Ink/Stitch sews them). Four written files were opened in
Embrilliance, a drawing of our own and three of the 56 designs, and show the right shapes, colors and size. For the three designs we saved a stitch file with Embrilliance:
it has our stitches, each within 0.07 mm. Not tested: changing the shapes in an edition that makes its own stitches, and sewing on a machine.

## Tests

`cargo test`. After a change, also sew a design in the program you convert to and compare it with the original: stitch count, thread length and covered area.

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you like.
