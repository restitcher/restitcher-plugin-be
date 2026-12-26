//! From the embroidery intent format to an Embrilliance design: shapes with their settings, and the stitches that belong to them.
//! Not every edition of the program makes stitches from shapes, so they have to be in the file.

use crate::file::{far, Path, Thread as Yarn, CUT_BEFORE, HANDLE, NODE_CORNER, ON_CURVE};
use crate::pack::{pack, steps, Item, Sheet, Tags, Value};
use embroidery_intent::{After, Document, Kind, Object, ObjectKind, Point, Severity, Size, Stitch, Thread, Underlay, UnderlayKind, Underlays, Warning};
use embroidery_sew::{settle, sew, How, Part};
use plugin_common::geometry::{parse, Matrix, Path as Drawn, Seg};
use plugin_common::pairs::paired;
use std::collections::BTreeMap;

/// Hoops that most machines have, in mm.
const HOOPS: [[u32; 2]; 6] = [[100, 100], [130, 180], [160, 260], [200, 200], [200, 300], [360, 200]];
/// The setting for satins that aren't split. It doesn't count then.
const LONGEST_SATIN: f64 = 7.0;

/// What the settings of the file can't say: a code, a text, and the objects it is about.
#[derive(Default)]
struct Notes(BTreeMap<(&'static str, &'static str), Vec<String>>);

impl Notes {
    /// The stitches are as the document wants them, but a setting next to them isn't.
    fn only_sewn(&mut self, o: &Object, is: bool, text: &'static str) {
        if is {
            self.0.entry(("only-in-stitches", text)).or_default().push(o.id.clone());
        }
    }
    fn into_warnings(self) -> impl Iterator<Item = Warning> {
        self.0.into_iter().map(|((code, text), mut ids)| {
            let count = Some(ids.len() as u32);
            let object = if ids.len() == 1 { ids.pop() } else { None };
            Warning { count, ..Warning::new(code, Severity::Changed, object.as_deref(), text) }
        })
    }
}

pub fn write(doc: &Document) -> Result<(Vec<u8>, Vec<Warning>), String> {
    if doc.kind != Kind::Design {
        return Err("only designs can be written as .be; a font can't".into());
    }
    let (mut settled, mut warnings) = settle(doc.clone());
    one_area_each(settled.objects.as_mut().unwrap_or(&mut vec![]));
    let sewn = sew(&settled);
    warnings.extend(sewn.warnings);
    if sewn.parts.is_empty() {
        return Err("there is nothing in this design that can be sewn".into());
    }
    let needles = || sewn.parts.iter().flat_map(|p| &p.needles).map(|n| n.at);
    let (low, high) = needles().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([0, 1].map(|i| l[i].min(p[i])), [0, 1].map(|i| h[i].max(p[i]))));
    // The program has the middle of the hoop at 0,0. Without a place of its own the design goes there. Moved by whole steps, every point stays as
    // exact as it was.
    let middle = [0, 1].map(|i| f64::from(steps(doc.hoop_center.map_or((low[i] + high[i]) / 2.0, |p| p[i]))) / crate::file::UNITS);
    let room = [0, 1].map(|i| 2.0 * (high[i] - middle[i]).max(middle[i] - low[i]));
    let yarns = yarns(&sewn.parts, &settled.palette);
    let mut notes = Notes::default();
    let mut items = vec![];
    for (k, (part, yarn)) in sewn.parts.iter().zip(&yarns).enumerate() {
        let same = k > 0 && yarns[k - 1] == *yarn;
        let stitches = Path {
            kind: "stitches".into(),
            closed: false,
            points: part.needles.iter().map(|n| n.at).collect(),
            flags: part.needles.iter().enumerate().map(|(i, n)| if n.how == How::Cut && (i > 0 || same) { CUT_BEFORE } else { 0 }).collect(),
        };
        let (kind, mut paths, mut tags) = shape(part, &mut notes);
        paths.insert(0, stitches);
        paths.iter_mut().flat_map(|p| &mut p.points).for_each(|p| *p = [p[0] - middle[0], p[1] - middle[1]]);
        let name = part.object.name.clone().unwrap_or_else(|| kind.into());
        let first = [("sTyp", text("Digitizer")), ("gentype", text(kind)), ("desname", Value::Text(name)), ("ID", Value::Whole(k as u32 + 1)), ("enum", Value::Whole(k as u32 + 1))];
        tags.splice(0..0, first);
        items.push(Item { paths, thread: yarn.clone(), tags });
    }
    warnings.extend(notes.into_warnings());
    let count = items.iter().map(|i| i.paths[0].points.len()).sum();
    let colors = 1 + yarns.windows(2).filter(|w| w[0] != w[1]).count();
    let name = doc.title.clone().unwrap_or_else(|| "Design".into());
    let sheet = Sheet { name, items, stitches: count, colors, corners: [low, high].map(|p| [p[0] - middle[0], p[1] - middle[1]]), hoop: hoop(doc.hoop_mm, room) };
    Ok((pack(&sheet)?, warnings))
}

fn text(t: &str) -> Value {
    Value::Text(t.into())
}

/// An object of the program has one outline with its holes. A fill of several areas becomes as many fills in a row.
fn one_area_each(objects: &mut Vec<Object>) {
    for o in std::mem::take(objects) {
        if let (true, Some(mut inner)) = (matches!(o.kind, ObjectKind::Lettering | ObjectKind::Motif), o.objects.clone()) {
            one_area_each(&mut inner);
            objects.push(Object { objects: Some(inner), ..o });
        } else if o.kind == ObjectKind::Fill && o.areas.len() > 1 {
            let last = o.areas.len() - 1;
            objects.extend(o.areas.iter().enumerate().map(|(i, a)| Object {
                id: if i == 0 { o.id.clone() } else { format!("{}-{}", o.id, i + 1) },
                areas: vec![a.clone()],
                entry: o.entry.filter(|_| i == 0),
                exit: o.exit.filter(|_| i == last),
                after: if i == last { o.after } else { Some(After::Auto) },
                ..o.clone()
            }));
        } else {
            objects.push(o);
        }
    }
}

/// The thread of every part. Where the machine has to stop without another color, the threads differ in what they are for: the first line
/// shows where the fabric goes, the second one holds it.
fn yarns(parts: &[Part], palette: &[Thread]) -> Vec<Yarn> {
    let of = |p: &Part| {
        let t = p.object.thread.as_ref().and_then(|id| palette.iter().find(|t| t.id == *id)).cloned().unwrap_or_default();
        let hex = if t.hex.is_empty() { "#000000".into() } else { t.hex };
        Yarn { hex, name: t.name, brand: t.brand, code: t.code, applique: 0 }
    };
    let mut out: Vec<Yarn> = parts.iter().map(of).collect();
    let mut from = 0;
    let mut before = 0; // what the parts before the last stop are for
    for i in 0..out.len() {
        if i + 1 < out.len() && out[i + 1] == out[i] && !parts[i].stop {
            continue;
        }
        let stops = parts[i].stop && out.get(i + 1) == Some(&out[from]);
        let role = match (stops, before) {
            (true, 1) => 2,
            (true, _) => 1,
            (false, _) => 0,
        };
        before = if stops { role } else { 0 };
        out[from..=i].iter_mut().for_each(|y| y.applique = role);
        from = i + 1;
    }
    out
}

fn hoop(wanted: Option<Point>, size: Point) -> [u32; 2] {
    let need = |s: Point| s.map(|v| v.ceil().clamp(1.0, 10_000.0) as u32);
    if let Some(h) = wanted.filter(|h| h.iter().all(|v| (10.0..3000.0).contains(v))) {
        return h.map(|v| v.round() as u32);
    }
    let size = need(size);
    HOOPS.into_iter().find(|h| h[0] >= size[0] && h[1] >= size[1]).unwrap_or(size)
}

/// In 0.1 mm.
fn tenths(mm: f64) -> Value {
    Value::Part(mm * 10.0)
}

fn number(size: &Option<Size>) -> f64 {
    size.as_ref().and_then(Size::value).unwrap_or(0.0)
}

fn line(d: &str) -> Option<Drawn> {
    parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()
}

/// The kind of an object, its outline and its settings.
fn shape(part: &Part, notes: &mut Notes) -> (&'static str, Vec<Path>, Tags) {
    let o = part.object;
    let plain = Stitch::default();
    let s = o.stitch.as_ref().unwrap_or(&plain);
    let under = match &o.underlay {
        Some(Underlays::List(l)) => l.as_slice(),
        _ => &[],
    };
    notes.only_sewn(o, s.push_mm.is_some_and(|v| v != 0.0), "push compensation is in the stitches, but the file has no setting for it");
    notes.only_sewn(o, s.pattern.as_ref().is_some_and(|p| p != "parallel" && p != "plain"), "the pattern of a satin or fill has no counterpart, so it is sewn plain");
    let mut found = match o.kind {
        ObjectKind::Satin if o.rails.is_some() => column(o, s, under, notes),
        ObjectKind::Satin => border(o, s, under, notes),
        ObjectKind::Fill => fill(o, s, under, notes),
        ObjectKind::Run => run(o, s, notes),
        _ => None,
    };
    if let Some((kind, _, tags)) = &mut found {
        let locked = |v: &Option<String>| Value::Whole(u32::from(v.as_deref() != Some("none")));
        tags.extend([("tiein", locked(&s.lock_start)), ("tieout", locked(&s.lock_end))]);
        if matches!(*kind, "column" | "steil") {
            tags.push(("ulstcnt", Value::Whole(part.underlay as u32)));
        }
    }
    found.unwrap_or_else(|| {
        let points: Vec<Point> = part.needles.iter().map(|n| n.at).collect();
        let outline = Path { kind: "outline".into(), closed: false, flags: vec![0; points.len()], points };
        ("manual", vec![outline], vec![("limit", tenths(10.0)), ("tiein", Value::Whole(0)), ("tieout", Value::Whole(0))])
    })
}

/// A line as the program keeps it: every node between its two handles, and on curves the points in between.
fn outline(kind: &str, d: &Drawn) -> Path {
    let mut pieces: Vec<(Point, Seg)> = vec![];
    let mut at = d.start;
    for s in &d.segs {
        if far(at, s.end()) > 1e-6 || matches!(s, Seg::Curve(..)) {
            pieces.push((at, *s));
        }
        at = s.end();
    }
    if d.closed && far(at, d.start) > 1e-6 {
        pieces.push((at, Seg::Line(d.start)));
    }
    let mut out = Path { kind: kind.into(), closed: d.closed, ..Default::default() };
    let mut add = |p: Point, flag: u32| {
        out.points.push(p);
        out.flags.push(flag);
    };
    // the handle before the first node belongs to the end of the last piece, if there is one
    let mut before = match pieces.last() {
        Some((_, Seg::Curve(_, c, _))) if d.closed => *c,
        _ => d.start,
    };
    for (start, s) in &pieces {
        let after = if let Seg::Curve(b, ..) = s { *b } else { *start };
        add(before, HANDLE);
        add(*start, NODE_CORNER);
        add(after, HANDLE);
        if let Seg::Curve(_, c, _) = s {
            let way = Drawn { start: *start, segs: vec![*s], closed: false }.points();
            way[1..way.len() - 1].iter().for_each(|p| add(*p, ON_CURVE));
            before = *c;
        } else {
            before = s.end();
        }
    }
    if let Some((_, s)) = pieces.last().filter(|_| !d.closed) {
        add(before, HANDLE);
        add(s.end(), NODE_CORNER);
        add(s.end(), HANDLE);
    }
    out
}

fn dots(kind: &str, points: Vec<Point>) -> Path {
    Path { kind: kind.into(), closed: false, flags: vec![NODE_CORNER; points.len()], points }
}

/// Pull compensation is one number in the file.
fn pull(o: &Object, s: &Stitch, notes: &mut Notes) -> f64 {
    let [a, b] = s.pull_mm.unwrap_or_default();
    notes.only_sewn(o, (a - b).abs() > 0.01, "pull compensation that differs from side to side is in the stitches; the setting has the middle of both");
    notes.only_sewn(o, s.pull_percent.is_some_and(|p| p != [0.0; 2]), "pull compensation in percent is in the stitches, but the file has no setting for it");
    (a + b) / 2.0
}

/// The settings that satins of both kinds have.
fn satin(o: &Object, s: &Stitch, under: &[Underlay], notes: &mut Notes) -> Tags {
    let split = s.split_mm.as_ref().and_then(Size::value);
    let mut tags = vec![
        ("density", tenths(number(&s.spacing_mm))),
        ("ss", Value::Whole(u32::from(s.short_stitch_inset != Some(0.0)))),
        ("PAT", Value::Whole(u32::from(split.is_some()))),
        ("sl", tenths(split.unwrap_or(LONGEST_SATIN))),
        ("GDS", Value::Whole(0)),
    ];
    let of = |kind| under.iter().find(|u| u.kind == kind);
    let (edge, zigzag) = (of(UnderlayKind::Edge), of(UnderlayKind::Zigzag));
    let inset = zigzag.or(edge).and_then(|u| u.inset_mm).unwrap_or(0.4);
    tags.extend([("ER", Value::Whole(edge.is_some().into())), ("UI", tenths(inset)), ("UL", tenths(edge.and_then(|u| u.length_mm).unwrap_or(2.5)))]);
    // one way: as far apart as it is; there and back: what the two make together
    let there_and_back = zigzag.is_some_and(|z| z.repeats != Some(1));
    let apart = zigzag.map_or(2.0, |z| number(&z.spacing_mm) / if there_and_back { 2.0 } else { 1.0 });
    tags.extend([("US", Value::Whole(zigzag.map_or(0, |_| 1 + u32::from(there_and_back)))), ("UD", tenths(apart))]);
    let other = under.iter().any(|u| u.kind == UnderlayKind::Center) || edge.zip(zigzag).is_some_and(|(a, b)| a.inset_mm != b.inset_mm);
    let more = zigzag.is_some_and(|z| z.repeats.is_some_and(|r| r > 2)) || under.len() > 2 || edge.is_some_and(|e| e.repeats.is_some_and(|r| r > 1));
    notes.only_sewn(o, other || more, UNDERLAY);
    tags
}

const UNDERLAY: &str = "part of the underlay is in the stitches, but the file has no setting for it";

fn column(o: &Object, s: &Stitch, under: &[Underlay], notes: &mut Notes) -> Option<(&'static str, Vec<Path>, Tags)> {
    let [a, b] = o.rails.as_ref()?.each_ref().map(|d| line(d));
    let (mut a, mut b) = (a?, b?);
    if a.closed && b.closed {
        // Both start at the same line across, and the outline goes around one side and back along the other.
        (a, b) = paired(&a, &b, &o.rungs, true);
        for side in [&mut a, &mut b] {
            if side.segs.last().is_some_and(|l| far(l.end(), side.start) > 1e-6) {
                side.segs.push(Seg::Line(side.start));
            }
            side.closed = false;
        }
    }
    let end = |p: &Drawn| p.segs.last().map_or(p.start, Seg::end);
    let half = |p: Point, q: Point| [0, 1].map(|i| (p[i] + q[i]) / 2.0);
    let ends = [o.entry.unwrap_or(half(a.start, b.start)), o.exit.unwrap_or(half(end(&a), end(&b)))];
    let back = b.reversed();
    let segs = a.segs.iter().copied().chain([Seg::Line(back.start)]).chain(back.segs).collect();
    let whole = Drawn { start: a.start, segs, closed: true };
    let mut paths = vec![outline("outline", &whole), dots("ss", ends.into())];
    if !o.rungs.is_empty() {
        let across = o.rungs.iter().flatten().copied().collect::<Vec<_>>();
        paths.push(Path { kind: "incl".into(), closed: false, flags: vec![0; across.len()], points: across });
    }
    let comp = pull(o, s, notes);
    let mut tags = satin(o, s, under, notes);
    tags.extend([("Comp", tenths(comp)), ("Seg", Value::Whole(1)), ("PassCnt", Value::Whole(1))]);
    Some(("column", paths, tags))
}

/// A satin along a line. Its width has the pull compensation in it: there is no setting for that here.
fn border(o: &Object, s: &Stitch, under: &[Underlay], notes: &mut Notes) -> Option<(&'static str, Vec<Path>, Tags)> {
    let d = line(o.center.as_ref()?)?;
    let (width, more) = (o.width_mm?, 2.0 * pull(o, s, notes));
    notes.only_sewn(o, more.abs() > 0.01, "the width of a satin border has its pull compensation in it");
    let ends = vec![o.entry.unwrap_or(d.start), o.exit.unwrap_or(d.segs.last().map_or(d.start, Seg::end))];
    let paths = vec![outline("outline", &d), dots("ss", ends)];
    let mut tags = satin(o, s, under, notes);
    tags.push(("width", tenths((width + more).max(0.1))));
    Some(("steil", paths, tags))
}

fn fill(o: &Object, s: &Stitch, under: &[Underlay], notes: &mut Notes) -> Option<(&'static str, Vec<Path>, Tags)> {
    let closed = |d: &String| line(d).map(|p| Drawn { closed: true, ..p });
    let area = o.areas.first()?;
    let mut paths = vec![outline("outline", &closed(&area.outline)?)];
    paths.extend(area.holes.iter().filter_map(closed).enumerate().map(|(i, h)| outline(&format!("hole{i}"), &h)));
    let ends: Vec<Point> = [o.entry, o.exit].into_iter().flatten().collect();
    if ends.len() == 2 {
        paths.push(dots("ss", ends));
    }
    let start = number(&s.spacing_mm);
    // the distance that takes as many rows
    let even = s.spacing_end_mm.filter(|e| (e - start).abs() > 1e-3 && *e > 0.0).map(|e| (e - start) / (e / start).ln());
    notes.only_sewn(o, even.is_some(), "a spacing that changes on the way is in the stitches; the setting has the one in between");
    let angle = s.angle_deg.unwrap_or(0.0);
    let mut tags = vec![
        ("angle", Value::Part(angle.rem_euclid(180.0))),
        ("density", tenths(2.0 * even.unwrap_or(start))),
        ("length", tenths(number(&s.length_mm))),
        ("minlen", Value::Part(10.0)),
        ("offset", Value::Part(100.0 / f64::from(s.stagger.unwrap_or(3).max(1)))),
        ("randomness", Value::Whole(0)),
        ("GDS", Value::Whole(0)),
        ("PAT", Value::Whole(2)),
        ("Comp", tenths(pull(o, s, notes))),
        ("FillType", text("fill")),
    ];
    // layers are bits: along the edge, and rows in three directions
    let bit = |u: &Underlay| match u.kind {
        UnderlayKind::Edge => 16,
        _ => match (u.angle_deg.unwrap_or(0.0) - angle).rem_euclid(180.0) {
            t if (t - 90.0).abs() < 5.0 => 2,
            t if (t - 45.0).abs() < 5.0 => 4,
            t if (t - 135.0).abs() < 5.0 => 8,
            _ => 0,
        },
    };
    let rows: Vec<&Underlay> = under.iter().filter(|u| u.kind == UnderlayKind::Rows).collect();
    let differ = rows.windows(2).any(|w| w[0].spacing_mm != w[1].spacing_mm) || under.windows(2).any(|w| w[0].inset_mm != w[1].inset_mm);
    let layers: u32 = under.iter().map(bit).fold(0, |all, b| all | b);
    let kept = layers.count_ones() as usize == under.len() && under.iter().all(|u| u.repeats.unwrap_or(1) == 1);
    notes.only_sewn(o, differ || !kept, UNDERLAY);
    let inset = under.first().and_then(|u| u.inset_mm).unwrap_or(0.4);
    let apart = rows.first().map_or(2.0, |u| number(&u.spacing_mm));
    tags.extend([("US", Value::Whole(layers)), ("UI", tenths(inset)), ("UD", tenths(2.0 * apart))]);
    Some(("fill", paths, tags))
}

fn run(o: &Object, s: &Stitch, notes: &mut Notes) -> Option<(&'static str, Vec<Path>, Tags)> {
    let d = line(o.path.as_ref()?)?;
    let end = d.segs.last().filter(|_| !d.closed).map_or(d.start, Seg::end);
    let (bean, repeats) = (s.bean.unwrap_or(0), s.repeats.unwrap_or(1));
    let kind = if bean > 0 { 2 } else { u32::from(repeats > 1) };
    notes.only_sewn(o, bean > 2 || bean > 0 && repeats > 1 || repeats > 2, "how often a line is sewn is in the stitches; the setting only knows twice, and three or five times as a bean stitch");
    let paths = vec![outline("outline", &d), dots("ss", vec![d.start, end])];
    let tags = vec![("StitchLength", tenths(number(&s.length_mm))), ("RunType", Value::Whole(kind)), ("5Pass", Value::Whole(u32::from(bean >= 2)))];
    Some(("Run", paths, tags))
}
