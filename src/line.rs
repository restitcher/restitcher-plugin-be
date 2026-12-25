//! Measuring lines, outlines and stitches. Everything in mm.

pub use crate::file::far;
use crate::file::Piece;
use embroidery_intent::Point;
use std::f64::consts::PI;

const STEPS: usize = 8; // points per curve: enough to measure with, the curves themselves are kept
/// Longer than this isn't sewn.
const JUMP: f64 = 15.0;
const TINY: f64 = 0.03;

/// To compare every point of one line with every step of another. Real objects need a hundredth of this.
pub fn is_too_much(line: &[Point], stitches: &[Point]) -> bool {
    stitches.len() > 100_000 || line.len().saturating_mul(stitches.len()) > 200_000_000
}

pub fn length(line: &[Point]) -> f64 {
    line.windows(2).map(|w| far(w[0], w[1])).sum()
}

/// The place on a line nearest to `p`: distance, and how far along.
pub fn nearest(p: Point, line: &[Point]) -> (f64, f64, Point) {
    let (mut best, mut gone) = ((f64::INFINITY, 0.0, p), 0.0);
    for w in line.windows(2) {
        let (d, e) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [p[0] - w[0][0], p[1] - w[0][1]]);
        let length = d[0].hypot(d[1]);
        let t = if length > 0.0 { ((e[0] * d[0] + e[1] * d[1]) / (length * length)).clamp(0.0, 1.0) } else { 0.0 };
        let on = [w[0][0] + t * d[0], w[0][1] + t * d[1]];
        if far(p, on) < best.0 {
            best = (far(p, on), gone + t * length, on);
        }
        gone += length;
    }
    best
}

/// The point this far along a line.
pub fn place(mut along: f64, line: &[Point]) -> Point {
    for w in line.windows(2) {
        let length = far(w[0], w[1]);
        if along <= length && length > 0.0 {
            return [0, 1].map(|i| w[0][i] + along / length * (w[1][i] - w[0][i]));
        }
        along -= length;
    }
    line[line.len() - 1]
}

fn is_straight(p: &Piece) -> bool {
    p[1] == p[0] && p[2] == p[3]
}

fn mix(a: Point, b: Point, t: f64) -> Point {
    [0, 1].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Cuts a curve in two.
fn cut(p: &Piece, t: f64) -> (Piece, Piece) {
    if is_straight(p) {
        let m = mix(p[0], p[3], t);
        return ([p[0], p[0], m, m], [m, m, p[3], p[3]]);
    }
    let (a, b, c) = (mix(p[0], p[1], t), mix(p[1], p[2], t), mix(p[2], p[3], t));
    let (d, e) = (mix(a, b, t), mix(b, c, t));
    let m = mix(d, e, t);
    ([p[0], a, d, m], [m, e, c, p[3]])
}

/// Short straight steps along the curves, with the piece and the place on it that each belongs to.
fn steps(pieces: &[Piece]) -> Vec<(Point, usize, f64)> {
    let mut out: Vec<(Point, usize, f64)> = pieces.first().map(|p| (p[0], 0, 0.0)).into_iter().collect();
    for (i, p) in pieces.iter().enumerate() {
        let n = if is_straight(p) { 1 } else { STEPS };
        out.extend((1..=n).map(|k| k as f64 / n as f64).map(|t| (cut(p, t).0[3], i, t)));
    }
    out
}

pub fn drawn(pieces: &[Piece]) -> Vec<Point> {
    steps(pieces).into_iter().map(|s| s.0).collect()
}

/// The part of a line between two places on it, still with its curves. In a closed one it may run past the beginning.
pub fn part(pieces: &[Piece], from: f64, to: f64) -> Vec<Piece> {
    let steps = steps(pieces);
    let full = length(&drawn(pieces));
    let at = |mut along: f64| {
        for w in steps.windows(2) {
            let l = far(w[0].0, w[1].0);
            if along <= l && l > 0.0 {
                let before = if w[0].1 == w[1].1 { w[0].2 } else { 0.0 };
                return (w[1].1, before + (w[1].2 - before) * along / l);
            }
            along -= l;
        }
        (pieces.len() - 1, 1.0)
    };
    let ((i, s), (k, t)) = (at(from.clamp(0.0, full)), at(to.clamp(0.0, full)));
    let mut out = vec![];
    if from < to && i == k {
        let s = if t > 0.0 { s / t } else { 0.0 };
        out.push(cut(&cut(&pieces[i], t).0, s).1);
    } else {
        out.push(cut(&pieces[i], s).1);
        out.extend(if from < to { &pieces[i + 1..k] } else { &pieces[i + 1..] });
        out.extend(if from < to { &[] } else { &pieces[..k] });
        out.push(cut(&pieces[k], t).0);
    }
    out.retain(|p| far(p[0], p[3]) > 1e-3 || !is_straight(p) && length(&drawn(&[*p])) > 1e-3);
    out
}

pub fn reversed(pieces: &[Piece]) -> Vec<Piece> {
    pieces.iter().rev().map(|p| [p[3], p[2], p[1], p[0]]).collect()
}

/// A line the way it is sewn: from its beginning, or the other way around, or in a closed one from where the first stitch is.
/// Often the machine first walks along the line to its beginning, and afterwards from its end to where the next shape starts.
pub struct Walked {
    pub before: Option<Vec<Piece>>,
    pub line: Vec<Piece>,
    pub after: Option<Vec<Piece>>,
}

/// `times`: how often the whole line is sewn, given the length of the thread that is left for it.
pub fn walked(pieces: Vec<Piece>, closed: bool, stitches: &[Point], times: impl Fn(f64) -> u32) -> (Walked, u32) {
    /// Shorter ways aren't worth an object.
    const FAR: f64 = 1.0;
    let mut line = drawn(&pieces);
    let full = length(&line);
    let mut pieces = pieces;
    let [Some(first), Some(last)] = [stitches.first(), stitches.last()] else { return (Walked { before: None, line: pieces, after: None }, 1) };
    // Where a line crosses itself at one of its ends, that place is on it twice.
    let on = |p: Point, line: &[Point]| match [line.first(), line.last()].map(|e| e.is_some_and(|e| far(*e, p) < 0.1)) {
        [true, false] => 0.0,
        [false, true] => full,
        _ => nearest(p, line).1,
    };
    let mut start = on(*first, &line);
    if closed {
        if start > 0.05 && start < full - 0.05 {
            pieces = part(&pieces, start, start);
            line = drawn(&pieces);
        }
        start = 0.0;
    } else {
        // which end does it get to first?
        let closest = |p: Point| (0..stitches.len()).min_by(|&a, &b| far(stitches[a], p).total_cmp(&far(stitches[b], p)));
        if closest(line[0]) > closest(line[line.len() - 1]) {
            pieces = reversed(&pieces);
            line = drawn(&pieces);
            start = full - start;
        }
    }
    let end = on(*last, &line);
    let before = (start > FAR).then(|| reversed(&part(&pieces, 0.0, start)));
    let used = used(stitches) - if before.is_some() { start } else { 0.0 };
    let times = times(used);
    let at_end = closed || times % 2 == 1;
    let after = if closed && end > full / 2.0 || !closed && at_end { (full - end > FAR).then(|| reversed(&part(&pieces, end, full))) } else { (end > FAR).then(|| part(&pieces, 0.0, end)) };
    (Walked { before, line: pieces, after }, times)
}

/// `ring` ends where it starts.
pub fn area(ring: &[Point]) -> f64 {
    ring.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs() / 2.0
}

pub fn contains(ring: &[Point], p: Point) -> bool {
    let crossed = |w: &&[Point]| (w[0][1] > p[1]) != (w[1][1] > p[1]) && w[0][0] + (p[1] - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]) > p[0];
    ring.windows(2).filter(crossed).count() % 2 == 1
}

/// The same line on and on: a long satin stitch is split into several, but it goes straight through. From needle point to needle point.
pub fn straight(stitches: &[Point]) -> Vec<(usize, usize)> {
    const BEND: f64 = 12.0;
    let mut out: Vec<(usize, usize)> = vec![];
    for i in 1..stitches.len() {
        let l = far(stitches[i - 1], stitches[i]);
        if l < TINY {
            continue;
        }
        let goes_on = out.last().is_some_and(|&(a, b)| {
            let (u, v) = (way(stitches[a], stitches[b]), way(stitches[b], stitches[i]));
            b + 1 >= i && far(stitches[a], stitches[b]).min(l) > 0.4 && (u - v + PI).rem_euclid(2.0 * PI) - PI < BEND.to_radians() && (u - v + PI).rem_euclid(2.0 * PI) - PI > -BEND.to_radians()
        });
        match out.last_mut() {
            Some(last) if goes_on => last.1 = i,
            _ => out.push((i - 1, i)),
        }
    }
    out
}

/// Whether a satin is sewn from its end to its beginning. For every way across, in the order they are sewn: how far along it lies.
/// The first ones can be underlay that goes there while the satin comes back, so the later half decides.
pub fn is_backwards(along: &[f64]) -> bool {
    let late = &along[along.len() / 2..];
    let (a, b) = late.split_at(late.len() / 2);
    let middle = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    !a.is_empty() && middle(b) < middle(a)
}

fn way(a: Point, b: Point) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0])
}

/// 0 to 90: how far the direction of a stitch is from an angle (counterclockwise as seen).
pub fn turned(a: Point, b: Point, angle: f64) -> f64 {
    let off = (-way(a, b).to_degrees() - angle).rem_euclid(180.0);
    off.min(180.0 - off)
}

/// All stitches, without the jumps.
pub fn sewn(stitches: &[Point]) -> impl Iterator<Item = (Point, Point, f64)> + '_ {
    stitches.windows(2).map(|w| (w[0], w[1], far(w[0], w[1]))).filter(|s| s.2 < JUMP)
}

pub fn used(stitches: &[Point]) -> f64 {
    sewn(stitches).map(|s| s.2).sum()
}

/// The shortest way from the first to the last of these stitches, along the thread between them. It may change over where threads cross.
pub fn route(stitches: &[Point]) -> Option<Vec<Point>> {
    const NEAR: f64 = 0.6;
    let n = stitches.len();
    if !(2..=1500).contains(&n) {
        return None;
    }
    let (mut cost, mut from, mut done) = (vec![f64::INFINITY; n], vec![0; n], vec![false; n]);
    cost[0] = 0.0;
    for _ in 0..n {
        let k = (0..n).filter(|&k| !done[k]).min_by(|&a, &b| cost[a].total_cmp(&cost[b]))?;
        if k == n - 1 {
            break;
        }
        done[k] = true;
        for i in 0..n {
            let l = far(stitches[k], stitches[i]);
            let way = if i.abs_diff(k) == 1 { l } else if l < NEAR { 2.0 * l + 0.01 } else { continue };
            if cost[k] + way < cost[i] {
                (cost[i], from[i]) = (cost[k] + way, k);
            }
        }
    }
    let mut out = vec![stitches[n - 1]];
    let mut k = n - 1;
    while k > 0 {
        k = from[k];
        out.push(stitches[k]);
    }
    out.reverse();
    Some(simpler(&out, 0.15))
}

/// Leaves out the points that are less than `least` away from the line without them.
fn simpler(line: &[Point], least: f64) -> Vec<Point> {
    let mut keep = vec![false; line.len()];
    let mut parts = vec![(0, line.len() - 1)];
    while let Some((a, b)) = parts.pop() {
        (keep[a], keep[b]) = (true, true);
        let off = |i: usize| nearest(line[i], &[line[a], line[b]]).0;
        if let Some(i) = (a + 1..b).max_by(|i, k| off(*i).total_cmp(&off(*k))).filter(|i| off(*i) > least) {
            parts.extend([(a, i), (i, b)]);
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}
