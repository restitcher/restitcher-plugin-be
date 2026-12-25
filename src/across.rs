//! Which way the stitches go in a column. The points on its two sides are not pairs; the stitches show it.

use crate::line::{far, length, nearest, place};
use embroidery_intent::Point;

/// One way across: from the first side to the second.
pub type Line = [Point; 2];

const FEWEST: usize = 4;

const SHORTEST: f64 = 0.8;
/// How far a line may land from where it would be without it, in mm.
const EVEN: f64 = 0.4;

/// The lines that set the direction of the stitches between two known sides, from one end to the other.
/// No lines if the stitches don't show it. `beside`: how far from a side a stitch may land.
pub fn directions(stitches: &[Point], sides: [&[Point]; 2], beside: f64) -> Vec<Line> {
    // every way from one side to the other, with where it lands on both
    let mut found: Vec<([f64; 2], Line)> = vec![];
    let mut from: Option<(usize, usize)> = None;
    for (i, &p) in stitches.iter().enumerate() {
        let [a, b] = sides.map(|s| nearest(p, s).0);
        if a.min(b) > beside {
            continue;
        }
        let side = usize::from(b < a);
        if let Some((start, before)) = from.filter(|f| f.1 != side) {
            let way: f64 = stitches[start..=i].windows(2).map(|w| far(w[0], w[1])).sum();
            let direct = far(stitches[start], p);
            if direct > SHORTEST && way < 1.15 * direct {
                let mut ends = [p; 2];
                ends[before] = stitches[start];
                let on = [0, 1].map(|k| nearest(ends[k], sides[k]));
                found.push((on.map(|o| o.1), on.map(|o| o.2)));
            }
        }
        from = Some((i, side));
    }
    // a zigzag slants one way and then the other, so the direction is what two lines have in common
    let found: Vec<([f64; 2], Line)> = in_order(found)
        .windows(2)
        .map(|w| [0, 1].map(|i| (w[0].0[i] + w[1].0[i]) / 2.0))
        .map(|at| (at, [0, 1].map(|i| place(at[i], sides[i]))))
        .collect();
    if found.len() < FEWEST {
        return vec![];
    }
    // Both sides are walked evenly between two lines, from their beginning to their end. So only the lines that change something are needed.
    let ends = sides.map(length);
    let at = |k: usize| if k == 0 { [0.0; 2] } else if k > found.len() { ends } else { found[k - 1].0 };
    let mut keep = vec![];
    let mut todo = vec![(0, found.len() + 1)];
    while let Some((a, b)) = todo.pop() {
        let (u, v) = (at(a), at(b));
        let off = |k: usize| {
            let part = (at(k)[0] - u[0] + at(k)[1] - u[1]) / (v[0] - u[0] + v[1] - u[1]).max(1e-9);
            (u[0] + part * (v[0] - u[0]) - at(k)[0]).abs()
        };
        if let Some((_, k)) = (a + 1..b).map(|k| (off(k), k)).max_by(|x, y| x.0.total_cmp(&y.0)).filter(|m| m.0 > EVEN) {
            keep.push(k);
            todo.extend([(k, b), (a, k)]);
        }
    }
    keep.sort_unstable();
    keep.into_iter().map(|k| found[k - 1].1).collect()
}

/// The most lines that go forward on both sides. What is left out is underlay.
pub fn in_order(mut lines: Vec<([f64; 2], Line)>) -> Vec<([f64; 2], Line)> {
    lines.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])));
    let mut ends: Vec<usize> = vec![]; // the line with the lowest end for every length
    let mut before = vec![usize::MAX; lines.len()];
    for i in 0..lines.len() {
        let at = ends.partition_point(|&k| lines[k].0[1] <= lines[i].0[1]);
        if at > 0 {
            before[i] = ends[at - 1];
        }
        if at == ends.len() { ends.push(i) } else { ends[at] = i }
    }
    let mut out = vec![];
    let mut at = ends.last().copied().unwrap_or(usize::MAX);
    while let Some(line) = lines.get(at) {
        out.push(*line);
        at = before[at];
    }
    out.reverse();
    out
}

/// How far beside these stitches a column with these lines would put its own, in mm: the middle one of all.
pub fn miss(lines: &[Line], stitches: &[Line], sides: [&[Point]; 2]) -> f64 {
    let on = |l: &Line| [0, 1].map(|i| nearest(l[i], sides[i]).1);
    let mut stops: Vec<[f64; 2]> = lines.iter().map(on).collect();
    stops.sort_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
    stops.insert(0, [0.0; 2]);
    stops.push(sides.map(length));
    if stops.windows(2).any(|w| w[1][0] < w[0][0] - 1e-6 || w[1][1] < w[0][1] - 1e-6) {
        return f64::INFINITY; // they cross
    }
    let off = |at: [f64; 2]| {
        let k = stops.iter().skip(1).position(|s| s[0] + s[1] >= at[0] + at[1]).unwrap_or(stops.len() - 2);
        let (u, v) = (stops[k], stops[k + 1]);
        let part = (at[0] - u[0] + at[1] - u[1]) / (v[0] - u[0] + v[1] - u[1]).max(1e-9);
        (u[0] + part * (v[0] - u[0]) - at[0]).abs()
    };
    // one slants one way and the next the other way
    let all: Vec<[f64; 2]> = stitches.iter().map(on).collect();
    let mut all: Vec<f64> = all.windows(2).map(|w| off([0, 1].map(|i| (w[0][i] + w[1][i]) / 2.0))).collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(f64::INFINITY)
}
