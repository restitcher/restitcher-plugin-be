# How a `.be` file is put together

Version 15, checked against 59 files. This repository has no code from the program and nothing from its maker's documentation. "Measured" means: compared with the stitches in the same file.

All numbers are little-endian. `u16`, `i16`, `u32`, `f32` as in Rust. "Name" means text that ends with a zero byte, and its length counts that byte.

## The file

| Part | Content |
|---|---|
| 18 bytes | `BRITONLEAPBE015BE` and a zero byte; `015` is the version |
| list with names | about the file: user, file name, stitch count, colors, width and height in 0.1 mm |
| body | mixed with a stream of numbers, see below; to 4 bytes before the end |
| u32 | the place of the table of names, counted from the start of the file, XOR `0xFFFFFFF0` |

**List with names:** `IDMDTL`, u32 count, then for each: u32 length, name, u32 length, value.
**Short list:** u32 count, then for each: u32 length of the name, u16 number of the name in the table, u32 length, value.

### The body is mixed, not locked

Every byte is XORed with a stream made from two numbers that are in the file: the place of the table (u32) and the version (u16, twice). There is no
key and no login in it. Those 8 bytes `b0`...`b7` fill three shift registers:

    r1 (19 bits) = b0 << 11 | b1 << 3 | b2 >> 5
    r2 (22 bits) = (b2 << 17 | b3 << 9 | b4 << 5 | b5 >> 7), lowest 22 bits
    r3 (23 bits) = (b5 << 15 | b6 << 8 | b7), lowest 23 bits

For every bit, look at bit 9 of `r1`, bit 11 of `r2` and bit 11 of `r3`. The registers whose bit is what most of the three have take a step: one to the
left, with the XOR of some of their bits coming in at the right (`r1`: 18, 17, 16, 13; `r2`: 21, 20, 16, 12; `r3`: 22, 21, 18, 17). The output is the XOR
of the lowest bits of all three. Eight of them make a byte, highest bit first. It starts right away, without a warm-up. (This is A5/1 with other
starting values.)

After that the body has: a short list about the page (`HoopWidth` and `HoopHeight`, u32 in 0.1 mm; `hoop` is a list with names, with `Width` and `Height` in whole mm), u32 size of the unpacked data, the data
packed with bzip2 but without its first four bytes `BZh9`, and at its place the table of names: a list with names, whose values are the u16 numbers.

**How sure:** certain. All 59 files unpack to exactly the size they say, and bzip2's own checksums fit. With one bit of the start changed there is
only noise.

## The unpacked data

    data:    u32 count, designs
    design:  u32 count, objects; short list
    object:  u32 count, paths; u32 count, threads; u32 count, pictures; short list
    path:    u32 n; n × u32 unknown; n × u32 flags; n × i16 steps right; n × i16 steps up; n × i16 always 0; short list
    thread:  "v1", red, green, blue, 0; u32 length, name; short list
    picture: "BBitmap", 1, 0; u32 width, u32 height; 4 bytes a pixel; 4 more if there are any; 52 bytes; list with names

**How sure:** certain. This reads every byte of all files, and the stitches add up to the count at the start of each file.

Coordinates are the sum of all steps so far, in 1/40 mm, with y pointing **up**. A design is as large as the file says at its start (55 of 56).

Names of settings differ in case between versions of the program (`gentype`, `GenType`, `genType`). Values are u32 or f32, and nothing says which.

### Flags of a point

| Bit | In an outline | In the stitches |
|---|---|---|
| `0x1` | | here the second thread of the object starts |
| `0x2` | | the thread is cut before this one |
| `0x10`, `0x20` | node | |
| `0x40` | handle of a curve: after its node, or before the next one. Also together with the bits of a node (`0x70`) | measured: this way every curve has two handles, and none goes more than 0.6 mm past the points on it (as nodes: 4.7 mm) |
| `0x100` | point on a curve, worked out by the program | |

Stitches lie within 0.01 mm of curves read this way. Higher bits mark rows and underlay; they aren't needed.

## Paths (`sTyp`)

| Kind | Meaning |
|---|---|
| `stitches` | every needle point, in order, as the program sews it |
| `outline`, `Shape` | the shape; for lines the line itself |
| `hole`, `hole0`... | holes of a fill |
| `incl` | pairs of points: lines across a column that set the direction |
| `curve0` | the line that the rows of a bent fill follow |
| `carve0`... | lines carved into a fill |
| `ss` | start and end, as set by hand. The first and last stitch can be somewhere else |
| `PSTrk`, `brch`, `brchee`, `fontobj0`..., `xfrm`, `orig`... | helpers of the program; not used |

## Objects (`gentype`)

`column`, `fill`, `Run`, `Satin` (letters), `steil` (a line with a width), `mfill` and `motif`, `edge`, `applique`, `lace`, `stipple`, `manual`, `frenchknot`, and `line`
(a guide for text, not sewn). Without one: only stitches.

Objects with the same `brch` number are sewn in one go. The first one has the stitches of all, the others have none.

### Settings, in 0.1 mm

| Setting | Meaning | How sure |
|---|---|---|
| `Density`, satin | from one stitch to the next on the same side, at a right angle to the stitch. Where stitches lie at a slant, they are further apart along the side | measured in 640 satins: 1.03 times |
| `SS`, satin | 0: every stitch reaches both sides. 1: where they are closer than about 0.24 mm on a side, some stop short of it, by 8 to 34% of the width | measured: with 0 none in 91 satins with a crowded side, with 1 most below 0.2 mm and none from 0.26 mm |
| `density`, fill | the same, so twice the distance between rows | measured |
| `Comp` | pull compensation on each side | measured |
| `SL`, `length` | longest satin stitch, if the satin is split at all, see `PAT`; stitch length of a fill | measured |
| `angle` | of the rows, in degrees, counterclockwise | measured |
| `offset` | shift from row to row, in percent of a stitch | read from the pictures |
| `width` | of a `steil` line | measured |
| `UI`, `UD`, `UL` | underlay: distance from the edge, spacing, stitch length. `UD` counts every second row in a fill | measured |
| `US`, fill | layers of underlay as bits: 2 across the rows, 4 and 8 the two diagonals, 16 along the edge | measured: 0.9 to 1.06 layers |
| `US`, satin | 0 none, 1 a zigzag one way, `UD` apart on a side, 2 a zigzag there and back, each `2 × UD` apart (as much thread), 3 unknown | measured |
| `ER` | satin underlay along both edges | seen in the stitches |
| `ulstcnt` | this many stitches at the start are underlay. For satins sewn in one go (`brch`), the underlay of all of them comes first | seen; not always there |
| `EdgeWalkInset`, `UnderSatinDens` | in letters: `UI` and `UD` | guessed from the numbers |
| `PassCnt` | how often a satin is sewn over itself | seen in the stitches |
| `StitchLength`, `RunType` | of a line; 0 once, 1 there and back, 2 bean stitch, from 3 on decorative | measured: 1, 2 to 3, 3 or 5 times the length |
| `5Pass` | 1: a bean stitch goes five times, not three | guessed from the name; one sample |
| `GDS`, `GDNS` | the spacing changes on the way | seen; the numbers are unknown |
| `PAT`, satin | 0: not split, stitches of up to 13 mm go all the way across. 1: split at `SL`. From 2 on: patterns, split too. Not there: either | measured: 39 of 47 satins with 0 and wide stitches are whole, all 26 with 1 are split |
| `PAT`, `embpat` | pattern | seen; the patterns are unknown |
| `curve` | the rows of a fill are bent | seen |
| `applique` | of a thread: 1 shows where the fabric goes, 2 holds it | seen |

The outline of a `Satin` has its points on the first and the second side in turn. The outline of a `column` is one closed line. Where it is cut in two
isn't in the file; it shows in the stitches.

### Letters that stay closed

`DRM0` on an object, or in the publisher's note `(c)` that stays with it, and `DRM_No_CTO` on a design: the publisher of the font limits what may be
done with its letters. If one of them isn't 0, the shapes aren't read.

## What a written file has

A file from this plugin has one design with everything above that is needed, and nothing else:

- **At the start:** `stitches`, `colors`, `needles`, `width`, `height`. No user, computer, file name or date.
- **Page:** `hoop`, `HoopWidth`, `HoopHeight`, `gridlines`, `metric`, `scnt`, `Size`, `filever`, `fileext`. The hoop is the one of the document, or the smallest usual one the design fits in where it lies.
- **Design:** `sTyp` (`Digitizer`), `desname`, `enum`, `colored`, `Size`. The middle of the hoop is at 0,0, and so is the design unless it was put somewhere else.
- **Every object:** `sTyp`, `gentype`, `desname`, `ID`, `enum`, its settings from the table, one thread, no picture. The paths are `stitches`, `outline`, and where they
  apply `ss`, `incl`, `hole0`.... The unknown numbers of the points are 0.
- **Kinds:** a satin with two sides is a `column`: along the first side, across, and back along the second. A satin along a line is a `steil`, with the pull compensation
  in its `width`. A fill of several areas becomes several `fill`s. Single stitches are a `manual`.
- **A stop without another color** is made with `applique`: two threads that look the same but are for different things.

## Not known

- Versions other than 15.
- What the program does with `Push0`, `Push1`, `FLP`, `FRP`, `LL`, `CMX`, `rnd` and others. No setting was found for how far a jump may be before the thread is cut.
- The words of a text and its font are in the design's list (`text`, `font`), but they are not converted.
