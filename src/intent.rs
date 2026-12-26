//! From what is in the file to the embroidery intent format. What the settings mean was measured on the stitches that are stored with them.

use crate::file::{far, Design, Object as Source, Page, Path, Piece, Thread as Yarn, COLOR_CHANGE, CUT_BEFORE};
use crate::line::{area, contains, drawn, is_backwards, is_too_much, length, nearest, reversed, route, sewn, straight, turned, used, walked, Walked};
use crate::rails;
use embroidery_intent::{After, Area, Document, Object, ObjectKind, Point, Severity, Size, Stitch, Thread, Underlay, UnderlayKind, Underlays, Warning};
use std::collections::{BTreeMap, BTreeSet};

/// Settings are in 0.1 mm.
const UNIT: f64 = 0.1;
/// Less than this part of a satin's thread goes across: then it isn't a plain one.
const ACROSS: f64 = 0.6;
/// Except if they are at most this much farther apart than the setting says. In a small satin there is more underlay than satin.
const APART: f64 = 1.7;
/// From this part on, the thread that isn't parallel to the rows is more than underlay and travel.
const IN_ROWS: f64 = 0.55;
/// Rows that follow a drawn line: if fewer of them are this close to one direction, straight rows would look different.
const NEARLY: (f64, f64) = (0.75, 5.0);
const PARALLEL: f64 = 12.0;
/// A stitch this far beside a line isn't on it.
const BESIDE: f64 = 0.25;
/// The file only says some of the places where the thread is cut. Where the next object starts farther away than this, it is too.
const TRIM_FROM: f64 = 3.0;
/// The start or end of a satin is noted if it is farther from its ends than this.
const AWAY: f64 = 2.0;
/// Denser than this only to cover foam.
const DENSE: f64 = 0.25;
/// The way from one branch to the next is noted if it is longer than this.
const WALK: f64 = 1.0;

type Counts = BTreeMap<(Severity, &'static str, &'static str), u32>;

pub fn document(page: &Page) -> Result<Document, String> {
    let mut out = Out { doc: Document::design("be"), objects: vec![], yarns: vec![], said: Counts::new() };
    out.doc.source.app = Some("Embrilliance".into());
    out.doc.source.format_version = Some(crate::file::VERSION.to_string());
    out.doc.hoop_mm = page.hoop;
    for (n, design) in page.designs.iter().enumerate() {
        out.design(design, n + 1);
    }
    let closed: u32 = page.designs.iter().map(|d| d.restricted).sum();
    if out.objects.is_empty() {
        return Err(if closed > 0 {
            "this design is made with a font whose publisher doesn't allow taking its letters apart, so it stays closed (protected-file)".into()
        } else {
            "there is nothing in this design that can be sewn".into()
        });
    }
    out.say_many(closed, Severity::Lost, "protected-part", "letters of a font whose publisher doesn't allow taking them apart were left out");
    for ((severity, code, text), count) in std::mem::take(&mut out.said) {
        out.doc.warnings.push(Warning { count: Some(count), ..Warning::new(code, severity, None, text) });
    }
    for d in &page.designs {
        for text in d.objects.iter().filter_map(|o| o.tags.copyright()) {
            if !out.doc.warnings.iter().any(|w| w.message.ends_with(&text)) {
                out.doc.warnings.push(Warning::new("copyright", Severity::Info, None, format!("letters in this design say: {text}")));
            }
        }
    }
    out.doc.objects = Some(out.objects);
    // The middle of the hoop is at 0,0.
    plugin_common::place::put(&mut out.doc, [0.0; 2])?;
    Ok(out.doc)
}

/// Stitches with their thread.
struct Sewn<'a> {
    points: &'a [Point],
    flags: &'a [u32],
    yarn: Yarn,
}

struct Out {
    doc: Document,
    objects: Vec<Object>,
    /// The thread of every object, for telling two of the same color apart.
    yarns: Vec<Yarn>,
    said: Counts,
}

impl Out {
    fn say(&mut self, severity: Severity, code: &'static str, text: &'static str) {
        self.say_many(1, severity, code, text);
    }
    fn say_many(&mut self, count: u32, severity: Severity, code: &'static str, text: &'static str) {
        if count > 0 {
            *self.said.entry((severity, code, text)).or_default() += count;
        }
    }

    fn design(&mut self, design: &Design, number: usize) {
        let mut last: Option<Point> = None;
        // branches are sewn in one go; the first one has the stitches of all
        let branch = |o: &Source| o.tags.number(&["brch"]).map(|b| b as i64);
        let mut empty: BTreeMap<i64, Vec<&Source>> = BTreeMap::new();
        let mut sewn = BTreeSet::new();
        for o in &design.objects {
            let Some(b) = branch(o) else { continue };
            if has_stitches(o) {
                sewn.insert(b);
            } else {
                empty.entry(b).or_default().push(o);
            }
        }
        let is_text = design.tags.has("text") || design.tags.has("Text");
        for (i, o) in design.objects.iter().enumerate() {
            let Some(stitches) = o.path("stitches").filter(|s| s.points.len() > 1) else {
                let known = kind(o) == "line" || branch(o).is_some_and(|b| sewn.contains(&b));
                if !known {
                    self.say(Severity::Lost, "without-stitches", "objects without stitches were left out");
                }
                continue;
            };
            let others = branch(o).and_then(|b| empty.remove(&b)).unwrap_or_default();
            let from = self.objects.len();
            for part in by_thread(o, stitches) {
                if others.is_empty() { self.add(o, &part) } else { self.branches(o, &others, &part) }
            }
            if self.objects.len() == from {
                continue;
            }
            if self.objects.len() - from > 1 {
                self.objects[from..].iter_mut().for_each(|p| p.group = Some(format!("d{number}-g{}", i + 1)));
            } else if is_text {
                self.objects[from].group = Some(format!("d{number}"));
            }
            let far = |p: Point| crate::file::far(p, stitches.points[0]) > TRIM_FROM;
            self.connect(from, stitches.flags[0] & CUT_BEFORE != 0 || last.is_some_and(far));
            last = stitches.points.last().copied();
        }
        if is_text {
            self.say(Severity::Changed, "text-became-shapes", "text comes over as the shapes of its letters; the words and the font are not kept");
        }
    }

    /// What happens between the objects before `from` and the ones that start there.
    fn connect(&mut self, from: usize, cut: bool) {
        for k in from.max(1)..self.objects.len() {
            let (a, b) = (&self.yarns[k - 1], &self.yarns[k]);
            let hex = |y: &Yarn| y.hex.clone();
            self.objects[k - 1].after = Some(if a != b && hex(a) == hex(b) {
                After::Stop // to put fabric there, or to cut it; another color stops the machine by itself
            } else if k == from && cut {
                After::Trim
            } else {
                continue;
            });
        }
    }

    fn push(&mut self, yarn: &Yarn, o: Object) {
        let same = |t: &Thread| t.hex == yarn.hex && t.name == yarn.name && t.brand == yarn.brand && t.code == yarn.code;
        let id = self.doc.palette.iter().find(|t| same(t)).map(|t| t.id.clone()).unwrap_or_else(|| {
            let id = format!("t{}", self.doc.palette.len() + 1);
            let Yarn { hex, name, brand, code, .. } = yarn.clone();
            self.doc.palette.push(Thread { id: id.clone(), hex, name, brand, code });
            id
        });
        self.yarns.push(yarn.clone());
        self.objects.push(Object { id: format!("o{}", self.objects.len() + 1), thread: Some(id), after: Some(After::Auto), ..o });
    }

    fn add(&mut self, o: &Source, sewn: &Sewn) {
        let done = match kind(o).as_str() {
            "column" => self.column(o, sewn, under(o)),
            "satin" => self.letter(o, sewn),
            "steil" | "edge" | "applique" => self.wide_line(o, sewn),
            "fill" => self.fill(o, sewn),
            "run" => self.run(o, sewn),
            _ => false,
        };
        if !done {
            self.stitches(o, sewn);
        }
    }

    /// The stitches as they are.
    fn stitches(&mut self, o: &Source, sewn: &Sewn) {
        let text = match kind(o).as_str() {
            "column" | "satin" | "steil" => "satins that are no plain zigzag between two sides come over as their stitches; their shape and settings are not kept",
            "fill" => "fills with bent rows come over as their stitches; their shape and settings are not kept",
            "run" => "decorative lines come over as their stitches; their pattern is not kept",
            "edge" | "applique" => "parts of an edge or applique come over as their stitches",
            "mfill" | "motif" => "motifs come over as their stitches; the pattern is not kept",
            "" | "manual" => "stitches without a shape stay stitches",
            _ => "objects of a kind that isn't known come over as their stitches",
        };
        let severity = if matches!(kind(o).as_str(), "" | "manual") { Severity::Info } else { Severity::Changed };
        self.say(severity, "stitches-only", text);
        self.as_sewn(sewn);
    }

    fn as_sewn(&mut self, sewn: &Sewn) {
        // the thread can be cut on the way
        let cuts = (1..sewn.points.len()).filter(|&i| sewn.flags[i] & CUT_BEFORE != 0);
        let cuts: Vec<usize> = std::iter::once(0).chain(cuts).chain([sewn.points.len()]).collect();
        let from = self.objects.len();
        for w in cuts.windows(2) {
            let mut points: Vec<Point> = sewn.points[w[0]..w[1]].iter().map(|p| p.map(|v| round(v, 4))).collect();
            points.dedup();
            if points.len() > 1 {
                self.push(&sewn.yarn, Object { kind: ObjectKind::Manual, points, ..Default::default() });
            }
        }
        let last = self.objects.len();
        self.objects[from..last].iter_mut().rev().skip(1).for_each(|o| o.after = Some(After::Trim));
    }

    fn column(&mut self, o: &Source, sewn: &Sewn, underlay: usize) -> bool {
        let Some(outline) = o.path("outline").map(Path::pieces).filter(|_| passes(o) <= 1.0) else { return false };
        let pull = o.tags.number(&["comp"]).unwrap_or(0.0) * UNIT;
        let (below, top) = sewn.points.split_at(underlay.min(sewn.points.len()));
        let Some(c) = rails::column(&outline, top, pull.max(0.0), &pairs(o.path("incl"))).filter(|c| is_satin(o, c.share, c.spacing.0.min(c.spacing.1))) else { return false };
        let measured = c.spacing;
        // where the machine comes from and goes to, if that isn't one of the ends
        let own = is_more(below, expected_underlay(o, &c.rails));
        // underlay that comes over as stitches leads to where the satin starts
        let start = if own { below.last() } else { sewn.points.first() };
        let entry = start.and_then(|p| away(p, c.rails.each_ref().map(|r| r.first().map(|x| x[0]))));
        let exit = sewn.points.last().and_then(|p| away(p, c.rails.each_ref().map(|r| r.last().map(|x| x[3]))));
        let slant = rails::slant(&c.rails, &c.rungs);
        if own {
            self.own_underlay(&Sewn { points: below, flags: &sewn.flags[..below.len()], yarn: sewn.yarn.clone() });
        }
        self.satin(o, sewn, c);
        if let Some(made) = self.objects.last_mut().filter(|_| own) {
            made.underlay = Some(Underlays::List(vec![]));
        }
        if let Some(made) = self.objects.last_mut() {
            (made.entry, made.exit) = (entry, exit);
        }
        self.spread(o, (measured.0 * slant, measured.1));
        true
    }

    /// Letters for foam have rows of stitches at both ends that cut the foam, and lace has a net that holds it together. No setting says so, so this underlay
    /// comes over as its stitches.
    fn own_underlay(&mut self, below: &Sewn) {
        self.say(Severity::Changed, "underlay-as-stitches", "an underlay with more than its settings say comes over as its stitches: foam is cut at the ends, or lace held together");
        self.as_sewn(below);
    }

    /// Some satins get denser or wider apart on the way. Those get the distance they have on average.
    fn spread(&mut self, o: &Source, (measured, by_thread): (f64, f64)) {
        let Some(stitch) = self.objects.last_mut().and_then(|o| o.stitch.as_mut()) else { return };
        let set = stitch.spacing_mm.as_ref().and_then(Size::value);
        // In 640 satins the ways across gave 1.03 times the setting and the thread 0.87 times, nearly always within a fifth of that. One that is sewn in two halves
        // has more ways across than were counted, so both have to say so.
        let differs = set.is_none_or(|s| measured < 0.8 * s && by_thread < 0.75 * s || measured > 1.3 * s && by_thread > 1.1 * s);
        // stitches that weren't recognized as ways across make it look wider, so the thread decides, unless they get denser on the way
        let graded = o.tags.number(&["gds"]).is_some_and(|v| v != 0.0);
        let measured = if graded { measured } else { by_thread / 0.87 };
        if differs || graded {
            stitch.spacing_mm = Some(Size::Fixed(round(measured.clamp(0.1, 10.0), 2)));
            self.objects.last_mut().into_iter().for_each(|o| o.guessed.push("stitch.spacing_mm".into()));
            self.say(Severity::Changed, "spacing-became-even", "a fill or satin whose stitches spread out got even ones");
        }
    }

    fn satin(&mut self, o: &Source, sewn: &Sewn, c: rails::Column) {
        let [a, b] = c.rails.each_ref().map(|r| curve(r, false));
        let mut guessed = vec!["rails".to_string()];
        if c.measured && !c.rungs.is_empty() {
            guessed.push("rungs".into());
        }
        let (mut stitch, underlay) = (self.satin_stitch(o, sewn), self.satin_underlay(o));
        if let (None, Some(part)) = (stitch.short_stitch_inset, c.short) {
            stitch.short_stitch_inset = Some(round(part, 2));
            guessed.push("stitch.short_stitch_inset".into());
        }
        self.push(&sewn.yarn, Object {
            kind: ObjectKind::Satin,
            rails: Some([a, b]),
            rungs: c.rungs.iter().map(|r| r.map(|p| p.map(|v| round(v, 4)))).collect(),
            stitch: Some(stitch),
            underlay: Some(underlay),
            guessed,
            ..Default::default()
        });
    }

    fn satin_stitch(&mut self, o: &Source, sewn: &Sewn) -> Stitch {
        let size = |names: &[&str]| o.tags.number(names).filter(|v| *v > 0.0).map(|v| round(v * UNIT, 3));
        let pattern = o.tags.number(&["pat"]).unwrap_or(0.0);
        if pattern >= 2.0 {
            self.say(Severity::Lost, "pattern-left-out", "the pattern of a satin or fill is not kept; it is sewn plain");
        }
        let pull = o.tags.number(&["comp"]).filter(|v| v.abs() < 50.0).map(|v| round(v * UNIT, 3));
        let spacing = size(&["density"]).filter(|v| *v < 20.0);
        Stitch {
            spacing_mm: spacing.map(Size::Fixed),
            // Without the setting every stitch reaches both sides, however crowded they are. Other programs pull every second one in, which leaves gaps.
            // Foam is very dense everywhere, and all stitches reach across there too.
            short_stitch_inset: (o.tags.number(&["ss"]) == Some(0.0) || spacing.is_some_and(|v| v < DENSE)).then_some(0.0),
            pull_mm: pull.map(|v| [v; 2]),
            split_mm: size(&["sl", "length"]).filter(|v| (1.0..=12.7).contains(v) && is_split(o, sewn.points, *v)).map(Size::Fixed),
            ..Default::default()
        }
    }

    fn satin_underlay(&mut self, o: &Source) -> Underlays {
        let size = |names: &[&str]| o.tags.number(names).filter(|v| (0.0..200.0).contains(v)).map(|v| round(v * UNIT, 3));
        let inset_mm = size(&["ui", "edgewalkinset"]);
        let Some(kind) = o.tags.number(&["us"]) else { return Underlays::Auto("auto".into()) };
        let mut list = vec![];
        if o.tags.number(&["er"]).is_some_and(|v| v != 0.0) {
            list.push(Underlay { kind: UnderlayKind::Edge, inset_mm, length_mm: size(&["ul"]).filter(|v| *v > 0.0), ..Default::default() });
        }
        if kind > 0.0 {
            // Kind 2 goes there and back, and the distance is what the two make together: each of them has twice that. Kind 1 only goes one way. Ink/Stitch always
            // goes there and back, so it becomes the same with as much thread.
            let spacing_mm = size(&["ud", "undersatindens"]).filter(|v| *v > 0.0).map(|v| Size::Fixed(round(2.0 * v, 3)));
            let repeats = Some(2);
            if kind == 1.0 {
                self.say(Severity::Info, "underlay-there-and-back", "a zigzag underlay that is sewn one way goes there and back, twice as wide apart: just as much thread");
            }
            list.push(Underlay { kind: UnderlayKind::Zigzag, inset_mm, spacing_mm, repeats, ..Default::default() });
        }
        if kind > 2.0 {
            self.say(Severity::Changed, "underlay-guessed", "an underlay of a kind that isn't known became a zigzag");
        }
        Underlays::List(list)
    }

    /// Columns that are sewn in one go. Their stitches are all together, so every column looks for its own.
    fn branches(&mut self, first: &Source, others: &[&Source], sewn: &Sewn) {
        let mut found: Vec<(usize, &Source, rails::Column)> = vec![];
        let all: Vec<&Source> = std::iter::once(first).chain(others.iter().copied()).collect();
        for &o in all.iter().filter(|o| kind(o) == "column" && passes(o) <= 1.0) {
            let outline = o.path("outline").map(Path::pieces).unwrap_or_default();
            let pull = o.tags.number(&["comp"]).unwrap_or(0.0).max(0.0) * UNIT;
            if let Some(c) = rails::column(&outline, sewn.points, pull, &pairs(o.path("incl"))) {
                found.push((c.cover.1, o, c));
            }
        }
        if found.len() < all.len() {
            return self.stitches(first, sewn);
        }
        found.sort_by_key(|f| f.0);
        // the underlay of all of them is sewn first
        let begin = found.iter().map(|f| f.2.cover.0).min().unwrap_or(0);
        let known = all.iter().map(|o| under(o)).sum::<usize>();
        let own = begin <= known && is_more(&sewn.points[..begin], found.iter().map(|f| expected_underlay(f.1, &f.2.rails)).sum());
        if own {
            self.own_underlay(&Sewn { points: &sewn.points[..begin], flags: &sewn.flags[..begin], yarn: sewn.yarn.clone() });
        }
        let mut before: Option<([Option<Point>; 2], usize)> = None; // where the last one ended, with which stitch
        let last_one = found.len() - 1;
        for (k, (_, o, c)) in found.into_iter().enumerate() {
            let begins = c.rails.each_ref().map(|r| r.first().map(|x| x[0]));
            let ends = c.rails.each_ref().map(|r| r.last().map(|x| x[3]));
            if let Some((ended, last)) = before {
                let gap = ended.iter().flatten().flat_map(|a| begins.iter().flatten().map(|b| far(*a, *b))).fold(f64::MAX, f64::min);
                let between = sewn.points.get(last..=c.cover.0).unwrap_or(&[]);
                if (last + 1..=c.cover.0).any(|i| sewn.flags[i] & CUT_BEFORE != 0) {
                    self.objects.last_mut().into_iter().for_each(|o| o.after = Some(After::Trim));
                } else if let Some(way) = route(between).filter(|_| gap > WALK) {
                    // the machine goes there under what it sews later
                    let pieces: Vec<Piece> = way.windows(2).map(|w| [w[0], w[0], w[1], w[1]]).collect();
                    self.push(&sewn.yarn, Object {
                        kind: ObjectKind::Run,
                        path: Some(curve(&pieces, false)),
                        stitch: Some(Stitch { length_mm: Some(Size::Fixed(2.5)), ..Default::default() }),
                        guessed: vec!["path".into(), "stitch.length_mm".into()],
                        ..Default::default()
                    });
                } else if gap > TRIM_FROM {
                    self.objects.last_mut().into_iter().for_each(|o| o.after = Some(After::Trim));
                }
            }
            // where the machine comes from and goes to, if that is on this one, but not at one of its ends
            let ring: Vec<Point> = c.rails.each_ref().map(|r| drawn(r)).into_iter().enumerate().flat_map(|(i, mut s)| {
                if i == 1 { s.reverse() }
                s
            }).collect();
            let ring = closed(ring);
            let on = |p: &&Point| contains(&ring, **p) || nearest(**p, &ring).0 < 0.5;
            let first = if own { sewn.points[..begin].last() } else { sewn.points.first() };
            let entry = first.filter(|_| before.is_none()).filter(on).and_then(|p| away(p, begins));
            let exit = sewn.points.last().filter(|_| k == last_one).filter(on).and_then(|p| away(p, ends));
            before = Some((ends, c.cover.1));
            self.satin(o, sewn, c);
            if let Some(made) = self.objects.last_mut() {
                (made.entry, made.exit) = (entry, exit);
                if own {
                    made.underlay = Some(Underlays::List(vec![]));
                }
            }
        }
    }

    /// Letters: the points of the outline are on the first and the second side in turn.
    fn letter(&mut self, o: &Source, sewn: &Sewn) -> bool {
        let Some(p) = o.path("outline").filter(|p| p.points.len() >= 4) else { return false };
        let side = |k: usize| p.points.iter().skip(k).step_by(2).copied().collect::<Vec<Point>>();
        let (a, b) = (side(0), side(1));
        let n = a.len().min(b.len());
        if is_too_much(&a, sewn.points) {
            return false;
        }
        let pull = o.tags.number(&["comp"]).unwrap_or(0.0).max(0.0) * UNIT;
        let ways = straight(sewn.points);
        let on = |p: Point, wide: f64| nearest(p, &a).0.min(nearest(p, &b).0) <= pull.max(0.3 * wide.min(1.0)) + BESIDE;
        let (mut across, mut all, mut count) = (0.0, 0.0, 0);
        let mut order = vec![];
        for (i, k) in ways {
            let (p, q) = (sewn.points[i], sewn.points[k]);
            let wide = far(p, q);
            all += wide;
            if on(p, wide) && on(q, wide) {
                across += wide;
                count += 1;
                order.push(nearest(if nearest(p, &a).0 < nearest(q, &a).0 { p } else { q }, &a).1);
            }
        }
        let spacing = length(&a).max(length(&b)) * 2.0 / f64::from(count.max(1));
        if length(&a).max(length(&b)) < 0.2 || !is_satin(o, across / all.max(0.1), spacing) {
            return false;
        }
        let straight_line = |s: &[Point]| s[..n].windows(2).map(|w| [w[0], w[0], w[1], w[1]]).filter(|p| p[0] != p[3]).collect();
        let sides: [Vec<Piece>; 2] = [straight_line(&a), straight_line(&b)];
        let rails = if is_backwards(&order) { sides.map(|s| reversed(&s)) } else { sides };
        let rungs = (1..n - 1).map(|i| [a[i], b[i]]).filter(|r| far(r[0], r[1]) > 0.1).collect();
        self.satin(o, sewn, rails::Column { rails, rungs, measured: false, cover: (0, 0), share: 1.0, spacing: (spacing, spacing), short: None });
        if let Some(made) = self.objects.last_mut() {
            made.guessed.clear();
        }
        true
    }

    /// A line sewn as a satin of one width.
    fn wide_line(&mut self, o: &Source, sewn: &Sewn) -> bool {
        let Some(path) = o.path("outline").or(o.path("shape")).filter(|p| p.points.len() > 1) else { return false };
        let Some(width) = o.tags.number(&["width"]).map(|v| v * UNIT).filter(|w| (0.3..20.0).contains(w)) else { return false };
        let mut pieces = path.pieces();
        let center = drawn(&pieces);
        if is_too_much(&center, sewn.points) {
            return false;
        }
        let mut tips: Vec<(bool, Piece)> = vec![];
        let (mut across, mut all, mut order) = (0.0, 0.0, vec![]);
        // it has round ends, so the stitches go on beyond the line
        let mut beyond = [0.0_f64; 2];
        if let ([a, .., b], false) = (&center[..], path.closed) {
            let heads = [(pieces.first().map(|p| heading(p[1], p[0], p[3])), a), (pieces.last().map(|p| heading(p[2], p[3], p[0])), b)];
            for (out, (head, end)) in beyond.iter_mut().zip(heads) {
                let Some(head) = head else { continue };
                let past = sewn.points[under(o).min(sewn.points.len())..].iter().filter(|p| far(**p, *end) < 0.75 * width).map(|p| (p[0] - end[0]) * head[0] + (p[1] - end[1]) * head[1]);
                *out = past.fold(0.0, f64::max).min(width / 2.0);
                if *out > 0.1 {
                    let tip = [end[0] + head[0] * *out, end[1] + head[1] * *out];
                    tips.push((end == a, [*end, *end, tip, tip]));
                }
            }
        }
        for (i, k) in straight(&sewn.points[under(o).min(sewn.points.len())..]) {
            let (p, q) = (sewn.points[under(o) + i], sewn.points[under(o) + k]);
            let ends = [p, q].iter().all(|p| (nearest(*p, &center).0 - width / 2.0).abs() < 0.15);
            all += far(p, q);
            if ends && far(p, q) > 0.7 * width {
                across += far(p, q);
                order.push(nearest(p, &center).1);
            }
        }
        if across < ACROSS * all || pieces.is_empty() {
            return false;
        }
        let longer = !tips.is_empty();
        for (first, tip) in tips {
            if first { pieces.splice(0..0, reversed(&[tip])).for_each(drop) } else { pieces.push(tip) }
        }
        if is_backwards(&order) {
            pieces = reversed(&pieces);
        }
        let (stitch, underlay) = (self.satin_stitch(o, sewn), self.satin_underlay(o));
        self.push(&sewn.yarn, Object {
            kind: ObjectKind::Satin,
            center: Some(curve(&pieces, path.closed)),
            width_mm: Some(round(width, 3)),
            guessed: if longer { vec!["center".into()] } else { vec![] },
            stitch: Some(Stitch { pull_mm: None, ..stitch }),
            underlay: Some(underlay),
            ..Default::default()
        });
        true
    }

    fn fill(&mut self, o: &Source, sewn: &Sewn) -> bool {
        let tag = |name: &str| o.tags.number(&[name]);
        let shape = |p: &Path| Some(p.pieces()).filter(|p| p.len() > 1);
        let Some(outline) = o.path("outline").or(o.path("shape")).and_then(shape) else { return false };
        let holes: Vec<Vec<Piece>> = o.paths.iter().filter(|p| is_numbered(&p.kind, "hole")).filter_map(shape).collect();
        let Some(rows) = tag("density").map(|v| v * UNIT / 2.0).filter(|v| (0.05..10.0).contains(v)) else { return false };
        let angle = tag("angle").unwrap_or(0.0).rem_euclid(180.0);
        let rings: Vec<Vec<Point>> = std::iter::once(&outline).chain(&holes).map(|p| closed(drawn(p))).collect();
        let size = area(&rings[0]) - rings[1..].iter().map(|r| area(r)).sum::<f64>();
        let in_rows: f64 = crate::line::sewn(sewn.points).filter(|s| turned(s.0, s.1, angle) < PARALLEL).map(|s| s.2).sum();
        let graded = tag("gds").is_some_and(|v| v != 0.0);
        // of the thread without its underlay, as far as that is known
        let layers = (tag("us").unwrap_or(0.0) as u32 & 0b1110).count_ones();
        let under = tag("ud").filter(|v| *v > 0.0).map_or(0.0, |v| f64::from(layers) * size / (v * UNIT / 2.0));
        let bent = tag("curve").is_some_and(|v| v != 0.0);
        let enough = if graded { 0.25 } else { IN_ROWS };
        if size < 0.5 || in_rows < enough * size / rows || in_rows < IN_ROWS * (used(sewn.points) - under).max(0.0) {
            return false;
        }
        let within = |turn: f64| crate::line::sewn(sewn.points).filter(|s| turned(s.0, s.1, angle) < turn).map(|s| s.2).sum::<f64>();
        if bent && within(NEARLY.1) < NEARLY.0 * within(40.0) {
            return false;
        }
        if bent {
            self.say(Severity::Changed, "rows-became-straight", "the slightly bent rows of a fill became straight");
        }
        let ends = if graded { gradient(&rings, sewn.points, angle) } else { None };
        if graded && ends.is_none() {
            self.say(Severity::Changed, "spacing-became-even", "a fill or satin whose stitches spread out got even ones");
        }
        let [start, end] = ends.unwrap_or([if graded { size / in_rows } else { rows }; 2]);
        if o.tags.number(&["pat"]).is_some_and(|v| v > 2.0) || o.tags.text("embpat").is_some() {
            self.say(Severity::Lost, "pattern-left-out", "the pattern of a satin or fill is not kept; it is sewn plain");
        }
        if o.paths.iter().any(|p| is_numbered(&p.kind, "carve") && p.points.len() > 1) {
            self.say(Severity::Lost, "carved-lines-left-out", "lines carved into a fill or satin are not kept");
        }
        let at = |p: Option<&Point>| p.map(|p| p.map(|v| round(v, 4)));
        let mut guessed = vec![];
        if graded {
            guessed.push("stitch.spacing_mm".to_string());
            guessed.extend(ends.map(|_| "stitch.spacing_end_mm".to_string()));
        }
        let stagger = tag("offset").filter(|v| *v > 1.0).map(|v| (100.0 / v).round().clamp(1.0, 20.0) as u32);
        let length = o.tags.number(&["length", "sl"]).map(|v| round(v * UNIT, 3)).filter(|v| (0.5..12.7).contains(v));
        self.push(&sewn.yarn, Object {
            kind: ObjectKind::Fill,
            areas: vec![Area { outline: curve(&outline, true), holes: holes.iter().map(|h| curve(h, true)).collect() }],
            stitch: Some(Stitch {
                spacing_mm: Some(Size::Fixed(round(start, 3))),
                spacing_end_mm: ends.map(|_| round(end, 3)),
                rows: Some(embroidery_intent::Rows::Straight),
                length_mm: length.map(Size::Fixed),
                angle_deg: Some(round(angle, 2)),
                stagger,
                pull_mm: tag("comp").filter(|v| v.abs() < 50.0).map(|v| [round(v * UNIT, 3); 2]),
                ..Default::default()
            }),
            underlay: Some(fill_underlay(o, angle, size, sewn.points)),
            entry: at(sewn.points.first()),
            exit: at(sewn.points.last()),
            guessed,
            ..Default::default()
        });
        true
    }

    fn run(&mut self, o: &Source, sewn: &Sewn) -> bool {
        let kind = o.tags.number(&["runtype"]).unwrap_or(0.0);
        let Some(path) = o.path("outline").or(o.path("shape")) else { return false };
        let pieces = path.pieces();
        let line = drawn(&pieces);
        let whole = length(&line);
        if !(0.0..=2.0).contains(&kind) || whole < 0.1 || is_too_much(&line, sewn.points) {
            return false;
        }
        let beside = sewn.points.iter().filter(|p| nearest(**p, &line).0 > BESIDE).count();
        // small stitches that hold the end of a thread cut corners
        if beside > 2 && beside * 20 > sewn.points.len() {
            return false;
        }
        let is_bean = kind == 2.0;
        // a bean stitch goes there, back and there again, and is at the end then
        let times = |used: f64| (used / whole).round().clamp(1.0, 9.0) as u32;
        let times = |used: f64| if is_bean { (times(used) - 1) / 2 * 2 + 1 } else { times(used) };
        let (Walked { before, line, after }, times) = walked(pieces, path.closed, sewn.points, times);
        let mut length_mm = o.tags.number(&["stitchlength"]).map(|v| round(v * UNIT, 3)).filter(|v| (0.2..12.7).contains(v)).map(Size::Fixed);
        let known = length_mm.is_some();
        if !known {
            let middle = crate::line::sewn(sewn.points).map(|s| s.2).filter(|l| *l > 0.3).collect();
            length_mm = median(middle).map(|v| Size::Fixed(round(v, 2)));
        }
        let guess = |g: &str| vec![g.to_string()];
        let run = |path: String, stitch: Stitch, guessed| Object { kind: ObjectKind::Run, path: Some(path), stitch: Some(stitch), guessed, ..Default::default() };
        let plain = Stitch { length_mm, ..Default::default() };
        let walk = |way: Option<Vec<Piece>>| way.filter(|w| !w.is_empty()).map(|w| run(curve(&w, false), plain.clone(), guess("path")));
        let whole = Stitch { repeats: (!is_bean && times > 1).then_some(times), bean: is_bean.then_some((times.max(3) - 1) / 2), ..plain.clone() };
        let main = run(curve(&line, path.closed), whole, if known { vec![] } else { guess("stitch.length_mm") });
        for o in walk(before).into_iter().chain([main]).chain(walk(after)) {
            self.push(&sewn.yarn, o);
        }
        true
    }
}

fn kind(o: &Source) -> String {
    o.tags.text("gentype").unwrap_or_default().to_lowercase()
}

/// Open zigzags can be sewn several times over themselves, like a bean stitch.
fn passes(o: &Source) -> f64 {
    o.tags.number(&["passcnt"]).unwrap_or(1.0)
}

/// Which way a line goes on beyond its end `at`: away from `near`, or from `other` if that is the same point.
fn heading(near: Point, at: Point, other: Point) -> Point {
    let from = if far(near, at) > 1e-3 { near } else { other };
    let long = far(from, at).max(1e-6);
    [(at[0] - from[0]) / long, (at[1] - from[1]) / long]
}

fn is_satin(o: &Source, share: f64, spacing: f64) -> bool {
    share > ACROSS || share > ACROSS / 2.0 && o.tags.number(&["density"]).is_some_and(|v| spacing < APART * v * UNIT)
}

/// Every satin has a length to split at, but only those with a pattern use it: without one (0) the stitches go all the way across. Older files don't say which
/// pattern, so the wide stitches decide wherever there are some.
fn is_split(o: &Source, stitches: &[Point], longest: f64) -> bool {
    let stitches = &stitches[under(o).min(stitches.len())..];
    // a zigzag turns back after every way; what doesn't is underlay
    let back = |a: (usize, usize), b: (usize, usize)| {
        let way = |w: (usize, usize)| [0, 1].map(|n| stitches[w.1][n] - stitches[w.0][n]);
        let (u, v) = (way(a), way(b));
        u[0] * v[0] + u[1] * v[1] < -0.7 * u[0].hypot(u[1]) * v[0].hypot(v[1])
    };
    let is_wide = |(i, k): &(usize, usize)| far(stitches[*i], stitches[*k]) > 1.1 * longest;
    let wide: Vec<(usize, usize)> = straight(stitches).windows(2).filter(|w| back(w[0], w[1])).map(|w| w[0]).filter(is_wide).collect();
    if wide.len() < 3 {
        return o.tags.number(&["pat"]) != Some(0.0);
    }
    let whole = wide.iter().filter(|w| stitches[w.0..=w.1].windows(2).any(|s| far(s[0], s[1]) > 1.1 * longest)).count();
    2 * whole <= wide.len()
}

fn has_stitches(o: &Source) -> bool {
    o.path("stitches").is_some_and(|s| s.points.len() > 1)
}

/// A place that is none of these ends.
fn away(p: &Point, ends: [Option<Point>; 2]) -> Option<Point> {
    ends.iter().flatten().all(|e| far(*e, *p) > AWAY).then(|| p.map(|v| round(v, 4)))
}

/// How many of the stitches are underlay.
fn under(o: &Source) -> usize {
    o.tags.number(&["ulstcnt"]).unwrap_or(0.0).max(0.0) as usize
}

/// About how much thread the settings of a satin's underlay ask for: along both edges, a zigzag of one way across per `UD`, and the way there.
fn expected_underlay(o: &Source, rails: &[Vec<Piece>; 2]) -> f64 {
    let tag = |names: &[&str]| o.tags.number(names).unwrap_or(0.0);
    let sides = rails.each_ref().map(|r| drawn(r));
    let long = (length(&sides[0]) + length(&sides[1])) / 2.0;
    let ring: Vec<Point> = sides[0].iter().chain(sides[1].iter().rev()).chain(sides[0].first()).copied().collect();
    let wide = (area(&ring) / long.max(0.5) - 2.0 * UNIT * tag(&["ui"])).max(0.0);
    let apart = tag(&["ud"]) * UNIT;
    let zigzag = if tag(&["us"]) > 0.0 && apart > 0.0 { long / apart * wide.hypot(apart) } else { 0.0 };
    long + zigzag + if tag(&["er"]) == 0.0 { 0.0 } else { 2.0 * long }
}

/// In 700 satins the underlay had 0.9 times the thread that is expected, and up to 1.9 times. Then nothing until 2.7 times: foam and lace.
fn is_more(below: &[Point], expected: f64) -> bool {
    let thread = length(below);
    thread > 2.3 * expected && thread > expected + 15.0
}

/// `hole`, `hole0`, `hole1`...
fn is_numbered(kind: &str, name: &str) -> bool {
    kind.to_lowercase().strip_prefix(name).is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
}

/// Some objects are sewn with two threads, one after the other.
fn by_thread<'a>(o: &Source, stitches: &'a Path) -> Vec<Sewn<'a>> {
    let cuts = (1..stitches.points.len()).filter(|&i| stitches.flags[i] & COLOR_CHANGE != 0).take(o.threads.len().saturating_sub(1));
    let cuts: Vec<usize> = std::iter::once(0).chain(cuts).chain([stitches.points.len()]).collect();
    let part = |(k, w): (usize, &[usize])| Sewn {
        points: &stitches.points[w[0]..w[1]],
        flags: &stitches.flags[w[0]..w[1]],
        yarn: o.threads.get(k).cloned().unwrap_or_else(|| Yarn { hex: "#000000".into(), ..Default::default() }),
    };
    cuts.windows(2).enumerate().map(part).filter(|s| s.points.len() > 1 && s.flags.len() == s.points.len()).collect()
}

fn pairs(p: Option<&Path>) -> Vec<[Point; 2]> {
    p.map_or(vec![], |p| p.points.as_chunks::<2>().0.to_vec())
}

fn closed(mut ring: Vec<Point>) -> Vec<Point> {
    ring.extend(ring.first().copied());
    ring
}

/// The layers of a fill's underlay are bits: across the rows, both diagonals, along the edge. In open fills the program leaves them out whatever the
/// setting says, so what counts is what was sewn.
fn fill_underlay(o: &Source, angle: f64, size: f64, stitches: &[Point]) -> Underlays {
    let tag = |name: &str| o.tags.number(&[name]);
    let Some(kind) = tag("us") else { return Underlays::Auto("auto".into()) };
    let kind = kind as u32;
    let inset_mm = tag("ui").filter(|v| (0.0..100.0).contains(v)).map(|v| round(v * UNIT, 3));
    let apart = tag("ud").filter(|v| *v > 0.0).map(|v| v * UNIT / 2.0);
    let is_there = |turn: f64| {
        let thread: f64 = crate::line::sewn(stitches).filter(|s| turned(s.0, s.1, angle + turn) < PARALLEL).map(|s| s.2).sum();
        apart.is_none_or(|v| thread > 0.4 * size / v)
    };
    let rows: Vec<f64> = [(4, 45.0), (8, 135.0), (2, 90.0)].into_iter().filter(|b| kind & b.0 != 0).map(|b| b.1).collect();
    let is_sewn = rows.is_empty() || rows.iter().any(|t| is_there(*t));
    let spacing = apart.map(|v| Size::Fixed(round(v, 3)));
    let mut list = vec![];
    if !is_sewn {
        return Underlays::List(list);
    }
    if kind & 16 != 0 || tag("edgewalk") == Some(1.0) {
        list.push(Underlay { kind: UnderlayKind::Edge, inset_mm, ..Default::default() });
    }
    for turn in rows {
        let angle_deg = Some(round((angle + turn) % 180.0, 2));
        list.push(Underlay { kind: UnderlayKind::Rows, inset_mm, spacing_mm: spacing.clone(), angle_deg, ..Default::default() });
    }
    Underlays::List(list)
}

/// How far apart the rows are where they start and where they end, if that changes evenly.
fn gradient(rings: &[Vec<Point>], stitches: &[Point], angle: f64) -> Option<[f64; 2]> {
    const BANDS: usize = 8;
    let (sin, cos) = angle.to_radians().sin_cos();
    // y points down: this grows from the side at the angle + 90 degrees to the other one
    let down = |p: Point| p[0] * sin + p[1] * cos;
    let along = |p: Point| p[0] * cos - p[1] * sin;
    let range = |f: &dyn Fn(Point) -> f64| rings[0].iter().map(|p| f(*p)).fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
    let ((top, bottom), (left, right)) = (range(&down), range(&along));
    let high = bottom - top;
    if high < 2.0 {
        return None;
    }
    let band = |v: f64| (((v - top) / high * BANDS as f64) as usize).min(BANDS - 1);
    let mut thread = [0.0; BANDS];
    for (p, q, l) in sewn(stitches).filter(|s| turned(s.0, s.1, angle) < PARALLEL) {
        thread[band((down(p) + down(q)) / 2.0)] += l;
    }
    let mut ground = [0.0; BANDS];
    const GRID: usize = 80;
    let (dx, dy) = ((right - left) / GRID as f64, high / GRID as f64);
    for i in 0..GRID {
        let v = top + (i as f64 + 0.5) * dy;
        for k in 0..GRID {
            let u = left + (k as f64 + 0.5) * dx;
            let p = [u * cos + v * sin, -u * sin + v * cos];
            if rings.iter().filter(|r| contains(r, p)).count() % 2 == 1 {
                ground[band(v)] += dx * dy;
            }
        }
    }
    // a straight line through the distances, where there is enough to measure
    let all: f64 = ground.iter().sum();
    let known: Vec<(f64, f64, f64)> = (0..BANDS).filter(|&b| ground[b] > 0.02 * all).map(|b| ((b as f64 + 0.5) / BANDS as f64, ground[b] / thread[b].max(1e-6), ground[b])).collect();
    let sum = |f: &dyn Fn(&(f64, f64, f64)) -> f64| known.iter().map(f).sum::<f64>();
    let w = sum(&|k| k.2);
    let (x, y) = (sum(&|k| k.2 * k.0) / w, sum(&|k| k.2 * k.1) / w);
    let slope = sum(&|k| k.2 * (k.0 - x) * (k.1 - y)) / sum(&|k| k.2 * (k.0 - x).powi(2));
    let off = known.iter().map(|k| (y + slope * (k.0 - x) - k.1).abs() / k.1).fold(0.0, f64::max);
    let ends = [y - slope * x, y + slope * (1.0 - x)];
    (off < 0.3 && ends.iter().all(|v| (0.1..5.0).contains(v))).then_some(ends)
}

fn median(mut all: Vec<f64>) -> Option<f64> {
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

fn round(v: f64, digits: usize) -> f64 {
    format!("{v:.digits$}").parse::<f64>().unwrap_or(v) + 0.0 // no "-0"
}

fn curve(pieces: &[Piece], closed: bool) -> String {
    let at = |p: Point| format!("{},{}", round(p[0], 4), round(p[1], 4));
    let mut d = pieces.first().map(|p| format!("M {}", at(p[0]))).unwrap_or_default();
    for p in pieces {
        if p[1] == p[0] && p[2] == p[3] {
            d += &format!(" L {}", at(p[3]));
        } else {
            d += &format!(" C {} {} {}", at(p[1]), at(p[2]), at(p[3]));
        }
    }
    if closed { d + " Z" } else { d }
}
