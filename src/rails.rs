//! The two sides of a column. The file has one closed outline; where it is cut in two shows in the stitches.

use crate::across::{directions, in_order, miss, Line};
use crate::file::{far, Piece};
use crate::line::{area, contains, drawn, is_backwards, is_too_much, length, nearest, part, place, reversed, straight};
use embroidery_intent::Point;

/// Places around the outline where it may be cut.
const PLACES: usize = 200;
/// Shorter ways say nothing about a direction.
const SHORTEST: f64 = 0.4;
/// A stitch may land this far beside the edge, besides the pull compensation.
const BESIDE: f64 = 0.3;
const FEWEST: usize = 3;
/// Satins aren't split this short.
const ROW_STITCH: f64 = 4.5;
/// Lines from the file are used if they put the stitches this close to where they are.
const GOOD: f64 = 0.35;

/// Where it starts and ends on the outline, which stitch it starts with, how long it is, how many stitches it has.
type Way = (f64, f64, usize, f64, usize);

pub struct Column {
    pub rails: [Vec<Piece>; 2],
    pub rungs: Vec<Line>,
    /// The lines come from the stitches, not from the file.
    pub measured: bool,
    /// The stitches that cover it, of those that were given: the first and the last one. What comes before is underlay.
    pub cover: (usize, usize),
    /// Which part of the thread that was given goes across it.
    pub share: f64,
    /// From one stitch to the next on the same side, if all that go across are spread evenly: counted, and from the length of the thread.
    pub spacing: (f64, f64),
    /// See `short`.
    pub short: Option<f64>,
}

pub fn column(outline: &[Piece], stitches: &[Point], pull: f64, given: &[Line]) -> Option<Column> {
    let ring = drawn(outline);
    if is_too_much(&ring, stitches) {
        return None;
    }
    let outline = &without_spurs(outline, stitches, pull + BESIDE)[..];
    let ring = drawn(outline);
    let full = length(&ring);
    if full < 1.0 {
        return None;
    }
    // Rows that run lengthwise also go from one end to the other, in several stitches each.
    let mut in_rows = 0;
    // every way across: where it starts and ends on the outline, and which stitch
    let near = |p: Point| Some(nearest(p, &ring)).filter(|n| n.0 <= pull + BESIDE).map(|n| n.1);
    let ways: Vec<Way> = straight(stitches)
        .into_iter()
        .filter_map(|(a, b)| {
            let (p, q) = (stitches[a], stitches[b]);
            let wide = far(p, q);
            let middle = [0, 1].map(|i| (p[i] + q[i]) / 2.0);
            (wide > SHORTEST && wide < 40.0 && contains(&ring, middle)).then_some(())?;
            let (u, v) = (near(p)?, near(q)?);
            // along an edge is not across
            let around = (v - u).rem_euclid(full);
            let (from, around) = if around <= full / 2.0 { (u, around) } else { (v, full - around) };
            let away = (1..8).map(|k| place((from + around * f64::from(k) / 8.0) % full, &ring)).map(|e| nearest(e, &[p, q]).0).fold(0.0, f64::max);
            (around > 1.1 * wide || away > pull + 0.2).then_some((u, v, a, wide, b - a))
        })
        .collect();
    let (c, d) = ends(&ways, full)?;
    // for every way: how far from the first cut it lands on both sides
    let round = |v: f64| v.rem_euclid(full);
    let one = round(d - c);
    let mut found: Vec<([f64; 2], Line)> = vec![];
    let mut order: Vec<(f64, usize, usize)> = vec![]; // how far along, from which stitch to which
    let mut thread = 0.0;
    for &(a, b, i, wide, n) in &ways {
        let (u, v) = (round(a - c), round(b - c));
        let (u, v) = match (u < one, v < one) {
            (true, false) => (u, full - v),
            (false, true) => (v, full - u),
            _ => continue,
        };
        found.push(([u, v], [[0.0; 2]; 2]));
        order.push((u / one + v / (full - one), i, i + n));
        thread += wide;
        in_rows += usize::from(n > 1 && wide / (n as f64) < ROW_STITCH);
    }
    let twice = ways.windows(3).filter(|w| (w[0].0 - w[2].0).abs().max((w[0].1 - w[2].1).abs()) < 0.1).count();
    let found = in_order(found);
    // sewn over itself: a zigzag of a thick line
    if found.len() < FEWEST || twice * 3 > ways.len() {
        return None;
    }
    let (first, cover) = (order.iter().map(|o| o.1).min()?, cover(&order));
    // the sides begin at the first way across and end at the last one
    let (start, stop) = (found[0].0, found[found.len() - 1].0);
    let last = |at: [f64; 2]| ways.iter().find(|w| {
        let (u, v) = (round(w.0 - c), round(w.1 - c));
        [u, full - v] == at || [v, full - u] == at
    });
    let closed = |at: [f64; 2], from: f64, to: f64| last(at).map_or([from, to], |w| closing(stitches, (w.2, w.2 + w.4), (outline, &ring), pull + BESIDE, from, to));
    let [f0, t0] = closed(start, round(c - start[1]), round(c + start[0]));
    let [f1, t1] = closed(stop, round(c + stop[0]), round(c - stop[1]));
    let [a0, b0] = end(outline, &ring, f0, t0);
    let [a1, b1] = end(outline, &ring, f1, t1);
    // `end` gives both going around the outline: the last point of one side and the first of the other
    let (first_side, second_side) = ((b0, a1), (b1, a0));
    // the sides and the two ends together are the whole outline, once around
    if round(first_side.1 - first_side.0) + round(second_side.1 - second_side.0) > full + 1e-6 {
        return None;
    }
    let rails = [part(outline, first_side.0, first_side.1), reversed(&part(outline, second_side.0, second_side.1))];
    let sides = rails.each_ref().map(|r| drawn(r));
    if sides.iter().any(|s| s.len() < 2 || length(s) < 0.3) {
        return None;
    }
    // it has to be the same shape
    let whole: Vec<Point> = sides[0].iter().chain(sides[1].iter().rev()).chain([&sides[0][0]]).copied().collect();
    if area(&whole) < 0.8 * area(&ring) {
        return None;
    }
    let [a, b] = [&sides[0][..], &sides[1][..]];
    let across: Vec<Line> = found.iter().map(|f| [f.0[0], full - f.0[1]].map(|v| place(round(v + c), &ring))).collect();
    let known: Vec<Line> = given.iter().map(|r| plugin_common::geometry::on_rails(r, a, b)).filter(|r| far(r[0], r[1]) > 0.1 && nearest(r[0], a).0.max(nearest(r[1], b).0) < 0.15).collect();
    let measured = directions(&stitches[first..], [a, b], pull + BESIDE);
    let (from_file, from_stitches) = (miss(&known, &across, [a, b]), miss(&measured, &across, [a, b]));
    let use_file = from_file <= GOOD.max(from_stitches);
    let total: f64 = straight(&stitches[first..]).iter().map(|&(i, k)| far(stitches[first + i], stitches[first + k])).sum();
    if in_rows * 2 > found.len() && stop[0] - start[0] + stop[1] - start[1] < 2.0 * thread / found.len() as f64 {
        return None;
    }
    // Counted, and from the thread: one that is sewn in two halves has more than the ways that follow each other.
    let spacing = (length(a).max(length(b)) * 2.0 / found.len() as f64, 2.0 * area(&ring) / thread);
    let order: Vec<f64> = order.iter().filter(|o| (cover.0..=cover.1).contains(&o.1)).map(|o| o.0).collect();
    let rails = if is_backwards(&order) { rails.map(|r| reversed(&r)) } else { rails };
    // lines drawn by hand can end just beside a side, and then don't cross it
    let onto = |p: Point, side: &[Point]| place(nearest(p, side).1, side);
    let rungs = if use_file { known } else { measured }.into_iter().map(|r| [onto(r[0], a), onto(r[1], b)]);
    // At the end of a side it says nothing new, and the program that reads it can take it for a side.
    let at_end = |p: Point, side: &[Point]| far(p, side[0]).min(far(p, side[side.len() - 1])) < 0.3;
    let rungs = rungs.filter(|r| !at_end(r[0], a) && !at_end(r[1], b)).collect();
    Some(Column { rails, rungs, measured: !use_file, cover, share: thread / total.max(0.1), spacing, short: short(outline, &stitches[first..], pull) })
}

/// Small loops that leave the outline at a corner and come back to it, with no stitches in them: the program doesn't sew those.
fn without_spurs(outline: &[Piece], stitches: &[Point], beside: f64) -> Vec<Piece> {
    const MOST: usize = 500;
    let mut left = outline.to_vec();
    let whole = area(&drawn(outline));
    let mut i = 0;
    while i < left.len() && left.len() <= MOST {
        let spur = (i + 1..left.len()).filter(|&k| far(left[i][0], left[k][0]) < 0.02).find_map(|k| {
            // the outline touches itself there: one of the two parts can be a spur
            let (inside, around) = (left[i..k].to_vec(), [&left[k..], &left[..i]].concat());
            let (small, large) = if area(&drawn(&inside)) < area(&drawn(&around)) { (inside, around) } else { (around, inside) };
            let ring = drawn(&small);
            // from side to side of it; what a neighbor sews over it is longer
            let is_across = |s: &&[Point]| {
                let middle = [0, 1].map(|n| (s[0][n] + s[1][n]) / 2.0);
                far(s[0], s[1]) > SHORTEST && contains(&ring, middle) && s.iter().all(|p| nearest(*p, &ring).0 <= beside)
            };
            (area(&ring) < 0.1 * whole && stitches.windows(2).filter(is_across).count() < FEWEST).then_some(large)
        });
        if let Some(rest) = spur {
            (left, i) = (rest, 0);
        } else {
            i += 1;
        }
    }
    left
}

/// The ways across that follow each other without much between them: the longest such part, and of similar ones the last.
fn cover(ways: &[(f64, usize, usize)]) -> (usize, usize) {
    const BETWEEN: usize = 6;
    let parts: Vec<&[(f64, usize, usize)]> = ways.chunk_by(|a, b| b.1 <= a.2 + BETWEEN).collect();
    let most = parts.iter().map(|p| p.len()).max().unwrap_or(0);
    let last = parts.iter().rev().find(|p| 2 * p.len() >= most).unwrap_or(&ways);
    (last.first().map_or(0, |w| w.1), last.last().map_or(0, |w| w.2))
}

/// The two places that separate the ends of the most ways.
fn ends(ways: &[Way], full: f64) -> Option<(f64, f64)> {
    const N: usize = PLACES;
    let bin = |v: f64| ((v / full * N as f64) as usize).min(N - 1);
    // sums[i][k]: ways that begin before i and end before k
    let mut sums = vec![[0_i32; N + 1]; N + 1];
    for w in ways {
        let (a, b) = (bin(w.0), bin(w.1));
        sums[a + 1][b + 1] += 1;
        sums[b + 1][a + 1] += 1;
    }
    for i in 1..=N {
        for k in 1..=N {
            sums[i][k] += sums[i - 1][k] + sums[i][k - 1] - sums[i - 1][k - 1];
        }
    }
    let mut best = (0, 0, 0);
    for i in 0..N {
        for k in i + 1..N {
            // one end between the two places, the other one not
            let inside = sums[k][k] - sums[i][k] - sums[k][i] + sums[i][i];
            let count = sums[k][N] - sums[i][N] - inside;
            if count > best.0 {
                best = (count, i, k);
            }
        }
    }
    (best.0 >= FEWEST as i32).then_some((full * best.1 as f64 / N as f64, full * best.2 as f64 / N as f64))
}

/// The last stitches of a satin run along its end, so they don't count as ways across. From the outermost way (the stitches `way`), follow the thread as long
/// as it goes from side to side on the outline between `from` and `to`, closer to each other every time. The sides go up to where it stops.
fn closing(stitches: &[Point], way: (usize, usize), (outline, ring): (&[Piece], &[Point]), beside: f64, from: f64, to: f64) -> [f64; 2] {
    const MOST: usize = 40;
    const SAME: f64 = 0.1;
    let full = length(ring);
    let over = (to - from).rem_euclid(full);
    if over > full / 2.0 {
        return [from, to];
    }
    let corners = corners(outline, from, over, full);
    let on = |i: usize| {
        let (off, at, _) = nearest(stitches[i], ring);
        (off <= beside).then_some((at - from + SAME).rem_euclid(full) - SAME)
    };
    let follow = |last: usize, on_way: &mut dyn Iterator<Item = usize>| {
        let mut left = [0.0, over];
        let mut steps = 0;
        let mut side = usize::from(on(last).is_some_and(|at| at > over / 2.0));
        for at in on_way.take(MOST).map_while(on) {
            side = 1 - side;
            let forward = if side == 0 { at - left[0] } else { left[1] - at };
            // a side stops at a corner; what goes on from there is the end itself
            let past_corner = corners.iter().any(|c| if side == 0 { *c > left[0] - SAME && *c < at - SAME } else { *c < left[1] + SAME && *c > at + SAME });
            if forward <= 0.0 || at < left[0] || at > left[1] || past_corner {
                break;
            }
            left[side] = at;
            steps += 1;
        }
        (steps, left)
    };
    let back = follow(way.0, &mut (0..way.0).rev());
    let forward = follow(way.1, &mut (way.1 + 1..stitches.len()));
    let left = if back.0 > forward.0 { back.1 } else { forward.1 };
    left.map(|v| (from + v).rem_euclid(full))
}

/// Stitches can lie at a slant. The spacing counts at a right angle to the stitch before, for `.be` as for Ink/Stitch. How much less that is than the distance
/// along the longer side, for a column from cross line to cross line.
pub fn slant(rails: &[Vec<Piece>; 2], rungs: &[[Point; 2]]) -> f64 {
    const STEP: f64 = 0.4;
    let sides = rails.each_ref().map(|r| drawn(r));
    let mut cuts: Vec<[f64; 2]> = rungs.iter().map(|r| [nearest(r[0], &sides[0]).1, nearest(r[1], &sides[1]).1]).collect();
    cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    cuts.insert(0, [0.0; 2]);
    cuts.push([length(&sides[0]), length(&sides[1])]);
    let (mut along, mut apart) = (0.0, 0.0);
    for w in cuts.windows(2) {
        let long = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        if long[1] < 0.0 {
            return 1.0;
        }
        let steps = (long[0].max(long[1]) / STEP).ceil().clamp(1.0, 2000.0) as u32;
        let at = |k: u32| [0, 1].map(|s| place(w[0][s] + long[s] * f64::from(k) / f64::from(steps), &sides[s]));
        for k in 0..steps {
            let ([p, q], [r, s]) = (at(k), at(k + 1));
            let wide = far(p, q);
            let step = far(p, r).max(far(q, s));
            along += step;
            let off = |a: Point, b: Point| ((b[0] - a[0]) * (q[1] - p[1]) - (b[1] - a[1]) * (q[0] - p[0])).abs() / wide;
            apart += if wide < 0.1 { step } else { off(p, r).max(off(q, s)) };
        }
    }
    if along > 0.1 { (apart / along).clamp(0.3, 1.0) } else { 1.0 }
}

/// How far stitches stop short of a crowded side, as a part of the width: the middle one of all that do. Their neighbors reach the side.
fn short(outline: &[Piece], stitches: &[Point], pull: f64) -> Option<f64> {
    const SHORT: f64 = 0.15;
    let ring = drawn(outline);
    if is_too_much(&ring, stitches) {
        return None;
    }
    let inside: Vec<f64> = stitches.iter().map(|p| if contains(&ring, *p) { nearest(*p, &ring).0 + pull } else { 0.0 }).collect();
    let mut found: Vec<f64> = (2..stitches.len().saturating_sub(2))
        .filter(|&k| inside[k] > SHORT && [k - 2, k - 1, k + 1, k + 2].iter().all(|&i| inside[i] <= SHORT))
        .filter(|&k| far(stitches[k - 2], stitches[k + 2]) < 0.6)
        .map(|k| inside[k] / (inside[k] + far(stitches[k], stitches[k + 1])))
        .filter(|part| *part < 0.5)
        .collect();
    found.sort_by(f64::total_cmp);
    found.get(found.len() / 2).copied().filter(|_| found.len() >= 3)
}

/// The corners of the outline from `from` on, up to `over` beyond it and a bit before and after.
fn corners(outline: &[Piece], from: f64, over: f64, full: f64) -> Vec<f64> {
    const BEFORE: f64 = 0.3;
    let mut corners = vec![];
    let mut gone = 0.0;
    for (i, p) in outline.iter().enumerate() {
        let before = &outline[(i + outline.len() - 1) % outline.len()];
        let (u, v) = (heading(&reversed(&[*before])[0]), heading(p));
        // `u` points back, so straight on is 180 degrees
        let turn = ((u - v).to_degrees().rem_euclid(360.0) - 180.0).abs();
        if turn > 35.0 {
            let on = (gone - from + BEFORE).rem_euclid(full);
            if on < over + 2.0 * BEFORE {
                corners.push(on - BEFORE);
            }
        }
        gone += length(&drawn(&[*p]));
    }
    corners.sort_by(f64::total_cmp);
    corners
}

/// Where the sides meet or stop at one end. `from` and `to` are the outermost stitch, the outline goes on from one to the other.
fn end(outline: &[Piece], ring: &[Point], from: f64, to: f64) -> [f64; 2] {
    /// How far beyond the last stitch a corner of the end can be, and how far before it.
    const REACH: f64 = 1.0;
    let full = length(ring);
    let round = |v: f64| v.rem_euclid(full);
    let mut over = round(to - from);
    if over > full / 2.0 {
        return [from, to];
    }
    // A stitch that lands on the end itself, between its two corners: the side stops at the corner before.
    let back = (2.0 * over).min(5.0).min((full - over) / 2.0);
    let is_straight = |a: f64, b: f64| b - a > 0.6 && far(place(round(a), ring), place(round(b), ring)) > 0.995 * (b - a);
    let around: Vec<f64> = corners(outline, from - back, over + 2.0 * back, full).into_iter().map(|c| c - back).collect();
    // the other corner can be a bit beside the stitch there
    let beside = |at: f64| around.iter().copied().filter(|c| (*c - at).abs() < 0.5).min_by(|a, b| (*a - at).abs().total_cmp(&(*b - at).abs())).unwrap_or(at);
    let mut from = from;
    if let Some(c) = around.iter().copied().filter(|c| *c < -0.3 && *c >= -back).find(|c| is_straight(from + c, from + beside(over))) {
        (from, over) = (round(from + c), over - c);
    } else if let Some(c) = around.iter().copied().filter(|c| *c > over + 0.3 && *c <= over + back).rfind(|c| is_straight(from + beside(0.0), from + c)) {
        over = c;
    }
    let to = round(from + over);
    let corners = corners(outline, from, over, full);
    // how far out the outline goes, from the line between the two stitches
    let (a, b) = (place(from, ring), place(to, ring));
    let wide = far(a, b);
    let out = |s: f64| {
        let p = place(round(from + s), ring);
        ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / wide.max(1e-6)
    };
    let tip = (0..=40).map(|k| over * f64::from(k) / 40.0).max_by(|s, t| out(*s).total_cmp(&out(*t))).unwrap_or(0.0);
    let is_flat = wide > 0.6 && out(tip) < (0.15 * wide).max(0.35) || wide > 0.25 && out(tip) < 0.1;
    match corners[..] {
        [corner] if wide > 1.0 && (is_flat || corner.abs().min((corner - over).abs()) < 0.5) => {
            // one corner of a slanted or half round end
            if corner.abs() < 0.5 { [round(from + corner), to] } else if (corner - over).abs() < 0.5 { [from, round(from + corner)] } else { [from, to] }
        }
        [corner] if out(corner) > 0.8 * out(tip) => [round(from + corner); 2],
        [] | [_] => if is_flat { [from, to] } else { [round(from + tip); 2] },
        [first, .., last] => {
            let near = |v: f64, to: f64| (v - to).abs() <= REACH;
            if !near(first, 0.0) && !near(last, over) {
                // The stitches there weren't found, for example under a neighbor. The sides go on to a straight end about as wide as the last stitch.
                let straight = |w: &&[f64]| far(place(round(from + w[0]), ring), place(round(from + w[1]), ring)) > 0.95 * (w[1] - w[0]);
                let fits = |w: &&[f64]| (0.4 * wide..1.6 * wide).contains(&(w[1] - w[0]));
                let off = |w: &[f64]| ((w[0] + w[1] - over) / 2.0).abs();
                if let Some(w) = corners.windows(2).filter(fits).filter(straight).min_by(|v, w| off(v).total_cmp(&off(w))) {
                    return [round(from + w[0]), round(from + w[1])];
                }
            }
            [round(from + if near(first, 0.0) { first } else { 0.0 }), round(from + if near(last, over) { last } else { over })]
        }
    }
}

fn heading(p: &Piece) -> f64 {
    let to = [p[1], p[2], p[3]].into_iter().find(|q| far(*q, p[0]) > 1e-3).unwrap_or(p[3]);
    (to[1] - p[0][1]).atan2(to[0] - p[0][0])
}
