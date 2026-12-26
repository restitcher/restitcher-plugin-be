//! The files here are built by hand, byte by byte; nothing comes from Embrilliance or its samples.

use crate::{file, intent, write::write};
use embroidery_intent::*;
use std::io::Read;

type P = (i16, i16); // 0.1 mm, y up

#[derive(Clone)]
struct Line {
    kind: &'static str,
    points: Vec<P>,
    flags: Vec<u32>,
    closed: bool,
}
#[derive(Clone, Default)]
struct Built {
    lines: Vec<Line>,
    threads: Vec<([u8; 3], Tags)>,
    pictures: Vec<[u32; 2]>,
    tags: Tags,
}
type Tags = Vec<(&'static str, Vec<u8>)>;

fn line(kind: &'static str, points: &[P], closed: bool) -> Line {
    Line { kind, points: points.into(), flags: vec![if kind == "outline" { 0x10 } else { 0 }; points.len()], closed }
}
fn whole(v: i32) -> Vec<u8> {
    v.to_le_bytes().into()
}
fn part(v: f32) -> Vec<u8> {
    v.to_le_bytes().into()
}
fn words(v: &str) -> Vec<u8> {
    [v.as_bytes(), b"\0"].concat()
}
fn number(n: usize) -> Vec<u8> {
    (n as u32).to_le_bytes().into()
}
fn block(b: &[u8]) -> Vec<u8> {
    [number(b.len()), b.into()].concat()
}

/// A list with its names written out.
fn list(items: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let each: Vec<u8> = items.iter().flat_map(|(k, v)| [block(&words(k)), block(v)].concat()).collect();
    [b"IDMDTL".to_vec(), number(items.len()), each].concat()
}

#[derive(Default)]
struct Writer {
    names: Vec<&'static str>,
}

impl Writer {
    fn tags(&mut self, tags: &Tags) -> Vec<u8> {
        let mut out = number(tags.len());
        for (name, value) in tags {
            let k = self.names.iter().position(|n| n == name).unwrap_or_else(|| {
                self.names.push(name);
                self.names.len() - 1
            });
            out.extend([number(name.len() + 1), (k as u16).to_le_bytes().into(), block(value)].concat());
        }
        out
    }
    fn object(&mut self, o: &Built) -> Vec<u8> {
        let mut out = number(o.lines.len());
        for l in &o.lines {
            // quarters of 0.1 mm, each as the step from the one before
            let steps = |f: fn(&P) -> i16| -> Vec<u8> {
                let v: Vec<i16> = std::iter::once(0).chain(l.points.iter().map(|p| f(p) * 4)).collect();
                v.windows(2).flat_map(|w| (w[1] - w[0]).to_le_bytes()).collect()
            };
            let flags = l.flags.iter().flat_map(|f| f.to_le_bytes()).collect();
            out.extend([number(l.points.len()), vec![0; 4 * l.points.len()], flags, steps(|p| p.0), steps(|p| p.1), vec![0; 2 * l.points.len()]].concat());
            out.extend(self.tags(&vec![("sTyp", words(l.kind)), ("Closed", whole(l.closed.into()))]));
        }
        out.extend(number(o.threads.len()));
        for (rgb, tags) in &o.threads {
            out.extend([b"v1".to_vec(), rgb.to_vec(), vec![0], block(b"\0")].concat());
            out.extend(self.tags(tags));
        }
        out.extend(number(o.pictures.len()));
        for [w, h] in &o.pictures {
            let n = (w * h) as usize;
            out.extend([b"BBitmap\x01\0".to_vec(), number(*w as usize), number(*h as usize), vec![7; 4 * n + if n > 0 { 4 } else { 0 } + 52], list(&[("a", whole(1))])].concat());
        }
        out.extend(self.tags(&o.tags));
        out
    }
}

fn payload(designs: &[(Vec<Built>, Tags)]) -> (Vec<u8>, Writer) {
    let mut w = Writer::default();
    let mut out = number(designs.len());
    for (objects, tags) in designs {
        out.extend(number(objects.len()));
        out.extend(objects.iter().flat_map(|o| w.object(o)).collect::<Vec<_>>());
        out.extend(w.tags(tags));
    }
    (out, w)
}

/// The whole file around a payload, which says it has `size` bytes.
fn packed(payload: &[u8], mut w: Writer, size: usize) -> Vec<u8> {
    let mut out = [&b"BRITONLEAPBE015BE\0"[..], &list(&[("user", words("somebody")), ("stitches", whole(1))])].concat();
    let start = out.len();
    let mut bytes = vec![];
    bzip2::read::BzEncoder::new(payload, bzip2::Compression::best()).read_to_end(&mut bytes).unwrap();
    let mut body = [w.tags(&vec![("HoopWidth", whole(1000)), ("HoopHeight", whole(1300))]), number(size), bytes[file::PACKED.len()..].into()].concat();
    let place = (start + body.len()) as u32;
    let names: Vec<(&str, Vec<u8>)> = w.names.iter().enumerate().map(|(i, n)| (*n, (i as u16).to_le_bytes().into())).collect();
    body.extend(list(&names));
    file::mix(place, file::VERSION, &mut body);
    out.extend(body);
    out.extend((place ^ file::PLACE).to_le_bytes());
    out
}

fn design(objects: &[Built]) -> Vec<u8> {
    let (p, w) = payload(&[(objects.into(), vec![])]);
    let size = p.len();
    packed(&p, w, size)
}

fn read(data: &[u8]) -> Result<Document, String> {
    let doc = intent::document(&file::parse(data)?)?;
    // what comes out must also pass the format's own checks
    assert_eq!(parse(&serde_json::to_string(&doc).unwrap()).as_ref(), Ok(&doc));
    Ok(doc)
}
fn objects(list: &[Built]) -> Vec<Object> {
    read(&design(list)).unwrap().objects.unwrap()
}
fn codes(doc: &Document) -> Vec<(&str, Option<u32>)> {
    doc.warnings.iter().map(|w| (w.code.as_str(), w.count)).collect()
}

fn blue() -> ([u8; 3], Tags) {
    ([0x12, 0x34, 0x56], vec![("Name", words("Blue")), ("Maker", words("Maker")), ("otherID", words("101"))])
}
fn red() -> ([u8; 3], Tags) {
    ([255, 0, 0], vec![("Name", words("Red"))])
}
fn built(kind: &'static str, lines: Vec<Line>, tags: Tags) -> Built {
    let tags = [vec![("gentype", words(kind))], tags].concat();
    Built { lines, threads: vec![blue()], tags, ..Default::default() }
}

/// Across a band 3 mm high and back, 0.4 mm further every time.
fn zigzag(from: i16, to: i16) -> Vec<P> {
    (0..=(to - from) / 2).map(|k| (from + 2 * k, if k % 2 == 0 { 0 } else { 30 })).collect()
}
fn bar(from: i16, to: i16) -> Vec<P> {
    vec![(from, 0), (to, 0), (to, 30), (from, 30)]
}
fn column() -> Built {
    let settings = vec![("Density", part(4.0)), ("Comp", part(2.0)), ("US", whole(1)), ("ER", whole(1)), ("UI", part(6.0)), ("UD", part(30.0)), ("UL", part(25.0)), ("SL", part(70.0))];
    built("column", vec![line("stitches", &zigzag(0, 120), false), line("outline", &bar(0, 120), true), line("incl", &[(40, 0), (40, 30)], false)], settings)
}
/// Rows from left to right and back, 0.2 mm apart, in stitches of 3 mm.
fn rows(size: i16) -> Vec<P> {
    let row = |k: i16| (0..=size / 30).map(move |s| if k % 2 == 0 { 30 * s } else { size - 30 * s }).map(move |x| (x, 2 * k + 1));
    (0..size / 2).flat_map(row).collect()
}
fn square(from: i16, to: i16) -> Vec<P> {
    vec![(from, from), (to, from), (to, to), (from, to)]
}
fn fill() -> Built {
    let settings = vec![("density", part(4.0)), ("Angle", part(180.0)), ("length", part(30.0)), ("offset", part(33.33)), ("US", whole(18)), ("UD", part(30.0)), ("UI", part(7.0))];
    built("fill", vec![line("stitches", &rows(150), false), line("outline", &square(0, 150), true)], settings)
}
fn run() -> Built {
    let there: Vec<P> = (0..=10).map(|k| (20 * k, 0)).collect();
    built("Run", vec![line("stitches", &there, false), line("outline", &[(0, 0), (200, 0)], false)], vec![("StitchLength", part(20.0)), ("RunType", whole(0))])
}
fn moved(o: Built, by: i16) -> Built {
    let go = |l: Line| Line { points: l.points.iter().map(|p| (p.0 + by, p.1)).collect(), ..l };
    Built { lines: o.lines.into_iter().map(go).collect(), ..o }
}
fn with(o: Built, name: &'static str, value: Vec<u8>) -> Built {
    let mut tags = o.tags;
    tags.retain(|t| t.0 != name);
    tags.push((name, value));
    Built { tags, ..o }
}
fn setting(o: &Object) -> &Stitch {
    o.stitch.as_ref().unwrap()
}
fn underlay(o: &Object) -> &[Underlay] {
    match &o.underlay {
        Some(Underlays::List(l)) => l,
        other => panic!("{other:?}"),
    }
}

/// The numbers come from another program, written before this one.
#[test]
fn the_body_is_mixed_with_these_numbers() {
    let mut zeros = [0; 12];
    file::mix(0x12345, 15, &mut zeros);
    assert_eq!(zeros, [116, 33, 224, 188, 197, 141, 208, 253, 158, 115, 253, 189]);
    file::mix(0x12345, 15, &mut zeros);
    assert_eq!(zeros, [0; 12]);
}

#[test]
fn a_column_becomes_a_satin_with_its_settings() {
    let doc = read(&design(&[column()])).unwrap();
    assert_eq!((doc.source.format.as_str(), doc.hoop_mm), ("be", Some([100.0, 130.0])));
    let t = &doc.palette[0];
    assert_eq!((t.hex.as_str(), t.name.as_deref(), t.brand.as_deref(), t.code.as_deref()), ("#123456", Some("Blue"), Some("Maker"), Some("101")));
    let [o] = &doc.objects.as_ref().unwrap()[..] else { panic!() };
    let mut rails = o.rails.clone().unwrap();
    rails.sort();
    assert_eq!(rails, ["M 0,-3 L 12,-3", "M 0,0 L 12,0"]);
    let s = setting(o);
    assert_eq!((s.spacing_mm.clone(), s.pull_mm, s.split_mm.clone()), (Some(Size::Fixed(0.4)), Some([0.2; 2]), Some(Size::Fixed(7.0))));
    let [e, z] = underlay(o) else { panic!() };
    assert_eq!((e.kind, e.inset_mm, e.length_mm), (UnderlayKind::Edge, Some(0.6), Some(2.5)));
    assert_eq!((z.kind, z.inset_mm, z.spacing_mm.clone()), (UnderlayKind::Zigzag, Some(0.6), Some(Size::Fixed(6.0))));
    assert_eq!((z.repeats, s.short_stitch_inset), (Some(2), None));
    let [[a, b]] = o.rungs[..] else { panic!("{:?}", o.rungs) };
    assert_eq!((a[0], b[0], (a[1] - b[1]).abs()), (4.0, 4.0, 3.0));
    assert_eq!(codes(&doc), [("underlay-there-and-back", Some(1))]);
}

/// The dot of an i: the last stitches run along the flat top, not across. The sides go up to the last one.
#[test]
fn a_round_end_is_not_cut_off() {
    let mut o = column();
    // it gets narrower in steps: 3, 2.6, 1.8 and 0.8 mm wide
    let end = [(122, 2), (124, 28), (126, 6), (127, 24), (128, 11), (128, 19)];
    o.lines[0] = line("stitches", &[zigzag(0, 120), end.to_vec()].concat(), false);
    o.lines[1] = line("outline", &[(0, 0), (120, 0), (122, 2), (126, 6), (128, 11), (128, 19), (127, 24), (124, 28), (120, 30), (0, 30)], true);
    let rails = objects(&[o])[0].rails.clone().unwrap();
    assert!(rails.iter().any(|r| r.ends_with("12.8,-1.1") || r.starts_with("M 12.8,-1.1")) && rails.iter().any(|r| r.ends_with("12.8,-1.9") || r.starts_with("M 12.8,-1.9")), "{rails:?}");
}

/// After the last way across, the thread runs back along the end. The sides stop at the corners anyway.
#[test]
fn a_side_stops_at_the_corner() {
    let mut o = column();
    o.lines[0] = line("stitches", &[zigzag(0, 120), vec![(120, 20), (120, 10), (120, 15)]].concat(), false);
    let mut rails = objects(&[o])[0].rails.clone().unwrap();
    rails.sort();
    assert_eq!(rails, ["M 0,-3 L 12,-3", "M 0,0 L 12,0"]);
}

/// The first stitch comes from the middle of the end. The side starts at the corner anyway.
#[test]
fn a_stitch_from_the_middle_of_the_end() {
    let mut o = column();
    let mut sewn = zigzag(0, 120);
    sewn[0] = (0, 12);
    o.lines[0] = line("stitches", &sewn, false);
    let mut rails = objects(&[o])[0].rails.clone().unwrap();
    rails.sort();
    assert_eq!(rails, ["M 0,-3 L 12,-3", "M 0,0 L 12,0"]);
}

/// Stitches at 45 degrees: 0.57 mm apart along the side are the 0.4 mm of the setting. When they are closer than that, what was measured counts.
#[test]
fn slanted_stitches_are_closer_together() {
    let slanted = || {
        let mut o = column();
        o.lines[0] = line("stitches", &(0..=60).map(|k| (2 * k + 30 * (k % 2), 30 * (k % 2))).collect::<Vec<_>>(), false);
        o.lines[1] = line("outline", &[(0, 0), (120, 0), (150, 30), (30, 30)], true);
        o.lines[2] = line("incl", &[(40, 0), (70, 30)], false);
        o
    };
    let [o] = &objects(&[slanted()])[..] else { panic!() };
    let Some(Size::Fixed(v)) = setting(o).spacing_mm else { panic!() };
    assert!((0.28..0.35).contains(&v), "{v}");
    assert!(o.guessed.iter().any(|g| g == "stitch.spacing_mm"));
    let mut o = slanted();
    o.lines[0] = line("stitches", &(0..=42).map(|k| (((2.83 * f64::from(k)) as i16) + 30 * (k % 2), 30 * (k % 2))).collect::<Vec<_>>(), false);
    let [o] = &objects(&[o])[..] else { panic!() };
    assert_eq!(setting(o).spacing_mm, Some(Size::Fixed(0.4)));
}

/// Without the setting, no stitch stops short of a crowded side. With it, how far they do is measured.
#[test]
fn short_stitches() {
    let inset = |o: &Built| setting(&objects(std::slice::from_ref(o))[0]).short_stitch_inset;
    let mut o = with(with(column(), "Comp", whole(0)), "SS", whole(0));
    assert_eq!(inset(&o), Some(0.0));
    o = with(o, "SS", whole(1));
    assert_eq!(inset(&o), None);
    // 0.2 mm apart on both sides, and every second one on the upper side ends 0.6 mm lower
    o.lines[0] = line("stitches", &(0..=60).map(|k| (k, [0, 30, 0, 24][k as usize % 4])).collect::<Vec<_>>(), false);
    o.lines[1] = line("outline", &bar(0, 60), true);
    let part = inset(&o).unwrap();
    assert!((part - 0.2).abs() < 0.02, "{part}");
}

/// Leaves the outline at a corner and comes back to it, and isn't sewn.
#[test]
fn a_spur_is_no_side() {
    let mut o = column();
    o.lines[1] = line("outline", &[(0, 0), (120, 0), (120, 30), (0, 30), (-12, 35), (-4, 40), (0, 30)], true);
    let [o] = &objects(&[o])[..] else { panic!() };
    let mut rails = o.rails.clone().unwrap();
    rails.sort();
    assert_eq!(rails, ["M 0,-3 L 12,-3", "M 0,0 L 12,0"]);
}

/// One that ends 0.1 mm before a side wouldn't cross it.
#[test]
fn lines_across_end_on_the_sides() {
    let mut o = column();
    o.lines[2] = line("incl", &[(40, 1), (40, 29)], false);
    let [o] = &objects(&[o])[..] else { panic!() };
    let [[a, b]] = o.rungs[..] else { panic!("{:?}", o.rungs) };
    assert_eq!((a[1].min(b[1]), a[1].max(b[1])), (-3.0, 0.0));
    let mut o = column();
    o.lines[2] = line("incl", &[(40, 0), (40, 30), (118, 0), (120, 30)], false);
    assert_eq!(objects(&[o])[0].rungs.len(), 1);
}

/// The lines in the file say: straight across. The stitches lean.
#[test]
fn directions_that_do_not_fit_the_stitches_are_measured() {
    let along = |k: i16, side: i16| if k <= 30 { k * [1, 3][side as usize] } else { [30, 90][side as usize] + (k - 30) * [3, 1][side as usize] };
    let sewn: Vec<P> = (0..=60).map(|k| (along(k, k % 2), 30 * (k % 2))).collect();
    let mut o = column();
    o.lines[0] = line("stitches", &sewn, false);
    let [o] = &objects(&[o])[..] else { panic!() };
    assert!(o.guessed.contains(&"rungs".to_string()), "{:?}", o.guessed);
    let lean = o.rungs.iter().map(|r| (r[0][0] - r[1][0]).abs()).fold(0.0, f64::max);
    assert!((lean - 6.0).abs() < 0.6, "{:?}", o.rungs);
}

#[test]
fn a_satin_starts_where_the_machine_does() {
    let starts = |points: Vec<P>| {
        let mut o = column();
        o.lines[0] = line("stitches", &points, false);
        objects(&[o]).remove(0).rails.unwrap().map(|r| r[2..].split(',').next().unwrap().to_string())
    };
    let there = zigzag(0, 120);
    let back: Vec<P> = there.iter().rev().copied().collect();
    assert_eq!(starts(there.clone()), ["0", "0"]);
    assert_eq!(starts(back.clone()), ["12", "12"]);
    // a wide zigzag as underlay goes there first
    let under = there.iter().enumerate().filter(|(k, _)| k % 10 < 2).map(|x| *x.1);
    assert_eq!(starts(under.chain(back).collect()), ["12", "12"]);
}

#[test]
fn a_round_shape_has_two_sides_that_meet() {
    let at = |a: f64| ((60.0 * a.to_radians().cos()).round() as i16, (40.0 * a.to_radians().sin()).round() as i16);
    let ring: Vec<P> = (0..24).map(|k| at(15.0 * f64::from(k))).collect();
    // the ends are left and right
    let sewn: Vec<P> = (-28..=28).map(|k: i16| (2 * k, (if k % 2 == 0 { 40.0 } else { -40.0 } * (1.0 - (2.0 * f64::from(k) / 60.0).powi(2)).sqrt()).round() as i16)).collect();
    let mut o = column();
    o.lines = vec![line("stitches", &sewn, false), line("outline", &ring, true)];
    let [o] = &objects(&[o])[..] else { panic!() };
    let [a, b] = o.rails.clone().unwrap();
    let ends = |d: &str| [d.split(' ').nth(1).unwrap().to_string(), d.rsplit(' ').next().unwrap().to_string()];
    assert_eq!(ends(&a), ends(&b));
    let x = ends(&a).map(|p| p.split(',').next().unwrap().parse::<f64>().unwrap());
    assert!((x[0] - x[1]).abs() > 11.98, "{x:?}");
}

#[test]
fn a_column_sewn_lengthwise_or_over_itself_keeps_its_stitches() {
    let row = |k: i16| (0..=4).map(move |s| if k % 2 == 0 { 30 * s } else { 120 - 30 * s }).map(move |x| (x, 1 + 4 * k));
    let mut o = column();
    o.lines[0] = line("stitches", &(0..8).flat_map(row).collect::<Vec<_>>(), false);
    let doc = read(&design(&[o])).unwrap();
    let made = &doc.objects.as_ref().unwrap()[0];
    assert_eq!((made.kind, made.points.len(), made.points[1]), (ObjectKind::Manual, 40, [3.0, -0.1]));
    assert_eq!(codes(&doc), [("stitches-only", Some(1))]);
    assert_eq!(objects(&[with(column(), "PassCnt", whole(5))])[0].kind, ObjectKind::Manual);
}

#[test]
fn a_fill_with_its_settings() {
    // the underlay: rows from bottom to top and back, 1.5 mm apart
    let across = (0..10).flat_map(|k| [(7 + 15 * k, if k % 2 == 0 { 7 } else { 143 }), (7 + 15 * k, if k % 2 == 0 { 143 } else { 7 })]);
    let mut under = fill();
    under.lines[0] = line("stitches", &across.chain(rows(150)).collect::<Vec<_>>(), false);
    let [o] = &objects(&[under])[..] else { panic!() };
    let s = setting(o);
    // the file counts every second row
    assert_eq!((o.kind, s.spacing_mm.clone(), s.length_mm.clone()), (ObjectKind::Fill, Some(Size::Fixed(0.2)), Some(Size::Fixed(3.0))));
    assert_eq!((s.angle_deg, s.stagger, o.entry, o.exit), (Some(0.0), Some(3), Some([0.7, -0.7]), Some([15.0, -14.9])));
    assert_eq!(o.areas[0].outline, "M 0,0 L 15,0 L 15,-15 L 0,-15 L 0,0 Z");
    let [e, r] = underlay(o) else { panic!() };
    assert_eq!((e.kind, r.kind, r.angle_deg, r.spacing_mm.clone()), (UnderlayKind::Edge, UnderlayKind::Rows, Some(90.0), Some(Size::Fixed(1.5))));
    // nothing was sewn below this one
    assert_eq!(underlay(&objects(&[fill()])[0]), []);
}

#[test]
fn holes_belong_to_the_fill() {
    let mut o = fill();
    o.lines.push(line("hole0", &square(40, 60), true));
    assert_eq!(objects(&[o])[0].areas[0].holes, ["M 4,-4 L 6,-4 L 6,-6 L 4,-6 L 4,-4 Z"]);
}

/// 0.2 mm apart below and 0.8 mm above.
#[test]
fn rows_that_spread_out() {
    let (mut sewn, mut y, mut k): (Vec<P>, f64, i32) = (vec![], 1.0, 0);
    while y < 300.0 {
        sewn.extend((0..=10).map(|s| (if k % 2 == 0 { 30 * s } else { 300 - 30 * s }, y.round() as i16)));
        y += 2.0 + 6.0 * y / 300.0;
        k += 1;
    }
    let mut o = with(with(fill(), "GDS", whole(1)), "US", whole(0));
    o.lines[0] = line("stitches", &sewn, false);
    o.lines[1] = line("outline", &square(0, 300), true);
    let [o] = &objects(&[o])[..] else { panic!() };
    // from the top down
    let (from, to) = (setting(o).spacing_mm.as_ref().and_then(Size::value).unwrap(), setting(o).spacing_end_mm.unwrap());
    assert!((from - 0.8).abs() < 0.1 && (to - 0.2).abs() < 0.08, "{from} {to}");
}

#[test]
fn bent_rows_and_motifs_keep_their_stitches() {
    let mut bent = with(fill(), "curve", whole(1));
    bent.lines[0].points.iter_mut().for_each(|p| p.1 += ((f64::from(p.0) - 75.0).powi(2) / 90.0) as i16);
    let doc = read(&design(&[bent, with(run(), "RunType", whole(7)), built("motif", vec![line("stitches", &[(0, 0), (9, 9), (20, 3)], false)], vec![])])).unwrap();
    assert!(doc.objects.as_ref().unwrap().iter().all(|o| o.kind == ObjectKind::Manual));
    assert_eq!(codes(&doc).len(), 3);
}

#[test]
fn lines_once_there_and_back_and_as_bean_stitches() {
    let sewn = run().lines[0].points.clone();
    let back = [&sewn[..], &sewn.iter().rev().skip(1).copied().collect::<Vec<_>>()].concat();
    let bean: Vec<P> = sewn.windows(2).flat_map(|w| [w[0], w[1], w[0]]).chain([(200, 0)]).collect();
    let of = |kind: i32, points: &[P]| {
        let mut o = with(run(), "RunType", whole(kind));
        o.lines[0] = line("stitches", points, false);
        let o = objects(&[o]).remove(0);
        let s = setting(&o).clone();
        assert_eq!((o.kind, o.path.as_deref(), s.length_mm), (ObjectKind::Run, Some("M 0,0 L 20,0"), Some(Size::Fixed(2.0))));
        (s.repeats, s.bean)
    };
    // sewn from the other end
    let mut o = run();
    o.lines[0].points.reverse();
    assert_eq!(objects(&[o])[0].path.as_deref(), Some("M 20,0 L 0,0"));
    assert_eq!((of(0, &sewn), of(1, &back), of(2, &bean)), ((None, None), (Some(2), None), (None, Some(1))));
}

/// The machine comes from a place in the middle and goes on from one near the end.
#[test]
fn the_way_to_the_beginning_of_a_line_is_kept() {
    let mut o = run();
    let points = (0..=3).rev().map(|k| 20 * k).chain((1..=10).map(|k| 20 * k)).chain([180, 160]);
    o.lines[0] = line("stitches", &points.map(|x| (x, 0)).collect::<Vec<_>>(), false);
    let made = objects(&[o]);
    assert_eq!(made.iter().map(|o| o.path.as_deref().unwrap()).collect::<Vec<_>>(), ["M 6,0 L 0,0", "M 0,0 L 20,0", "M 20,0 L 16,0"]);
    assert!(made.iter().all(|o| setting(o).repeats.is_none() && o.after == Some(After::Auto)));
}

#[test]
fn a_letter_has_its_sides_in_turn() {
    let points: Vec<P> = [(0, 0), (0, 30), (60, 0), (50, 30), (120, 0), (110, 30)].into();
    let sewn: Vec<P> = (0..=60).map(|k| (if k % 2 == 0 { 2 * k } else { 2 * k - k / 6 }, 30 * (k % 2))).collect();
    let letter = built("Satin", vec![line("stitches", &sewn, false), line("outline", &points, false)], vec![("Density", part(4.0)), ("US", whole(1)), ("UnderSatinDens", part(18.0)), ("EdgeWalkInset", part(8.0))]);
    let [o] = &objects(&[letter])[..] else { panic!() };
    assert_eq!(o.rails, Some(["M 0,0 L 6,0 L 12,0".to_string(), "M 0,-3 L 5,-3 L 11,-3".to_string()]));
    assert_eq!((o.rungs.clone(), o.guessed.len()), (vec![[[6.0, 0.0], [5.0, -3.0]]], 0));
    assert_eq!((underlay(o)[0].inset_mm, underlay(o)[0].spacing_mm.clone()), (Some(0.8), Some(Size::Fixed(3.6))));
}

#[test]
fn a_line_with_a_width() {
    let o = built("steil", vec![line("stitches", &zigzag(0, 120), false), line("outline", &[(0, 15), (120, 15)], false)], vec![("width", part(30.0)), ("density", part(4.0))]);
    let [o] = &objects(&[o])[..] else { panic!() };
    assert_eq!((o.center.as_deref(), o.width_mm), (Some("M 0,-1.5 L 12,-1.5"), Some(3.0)));
}

/// The first one has the stitches of both, and the second one is sewn first.
#[test]
fn branches_find_their_own_stitches() {
    let tagged = |o| with(o, "brch", whole(4));
    let (mut first, mut second) = (tagged(column()), tagged(moved(column(), 200)));
    first.lines[0] = line("stitches", &[zigzag(200, 320), zigzag(0, 120)].concat(), false);
    second.lines[0] = line("stitches", &[], false);
    let made = objects(&[first.clone(), second.clone()]);
    // with the way from the end of one to the beginning of the other
    let [a, way, b] = &made[..] else { panic!("{made:?}") };
    let begins = |o: &Object| o.rails.clone().unwrap().map(|r| r[2..].split(',').next().unwrap().to_string());
    assert_eq!((begins(a), begins(b)), (["20", "20"].map(String::from), ["0", "0"].map(String::from)));
    assert!(way.path.as_deref().unwrap().contains(" L 32,0 L 0,0 "), "{way:?}");
    assert!(made[0].group.is_some() && made[0].group == made[1].group);
    // no way if the thread is cut there
    let n = zigzag(200, 320).len();
    first.lines[0].flags[n] = 2;
    let made = objects(&[first, second]);
    assert_eq!(made.iter().map(|o| (o.kind, o.after)).collect::<Vec<_>>(), [(ObjectKind::Satin, Some(After::Trim)), (ObjectKind::Satin, Some(After::Auto))]);
}

/// The last branch is sewn from its end to the middle, and the thread goes on from there.
#[test]
fn branches_end_where_the_machine_leaves_them() {
    let tagged = |o| with(o, "brch", whole(4));
    let (mut first, mut second) = (tagged(column()), tagged(moved(column(), 200)));
    let to_the_middle = [zigzag(0, 120), zigzag(200, 320), vec![(290, 15), (260, 15)]].concat();
    first.lines[0] = line("stitches", &to_the_middle, false);
    second.lines[0] = line("stitches", &[], false);
    let made = objects(&[first, second]);
    let satins: Vec<&Object> = made.iter().filter(|o| o.kind == ObjectKind::Satin).collect();
    assert_eq!((satins[0].exit, satins[1].entry, satins[1].exit), (None, None, Some([26.0, -1.5])));
}

/// Sewn from the middle to one end, then from the other end to the middle.
#[test]
fn a_dot_sewn_in_two_halves_keeps_its_spacing() {
    let mut o = column();
    let back: Vec<P> = zigzag(0, 60).into_iter().rev().collect();
    o.lines[0] = line("stitches", &[zigzag(60, 120), vec![(120, 15), (60, 15)], back].concat(), false);
    assert_eq!(setting(&objects(&[o])[0]).spacing_mm, Some(Size::Fixed(0.4)));
}

/// `0x70` has the bits of a node, but it is a handle.
#[test]
fn a_handle_with_the_bits_of_a_node() {
    let read = |flag: u32| {
        let mut o = run();
        o.lines[1] = Line { flags: vec![0x10, 0x40, flag, 0x10], ..line("outline", &[(0, 0), (0, 55), (45, 100), (100, 100)], false) };
        o.lines[0] = line("stitches", &(0..=20).map(|k| f64::from(k) / 20.0).map(|t: f64| ((3.0 * t * t * (1.0 - t) * 45.0 + t.powi(3) * 100.0).round() as i16, ((3.0 * t * (1.0 - t) * (1.0 - t) * 55.0 + 3.0 * t * t * (1.0 - t) * 100.0) + t.powi(3) * 100.0).round() as i16)).collect::<Vec<_>>(), false);
        objects(&[o])[0].path.clone()
    };
    assert!(read(0x40).is_some());
    assert_eq!(read(0x70), read(0x40));
}

#[test]
fn curves_and_the_points_worked_out_on_them() {
    let mut o = run();
    let round = [(0, 0), (0, 0), (0, 55), (45, 100), (100, 100)]; // node, handle, a point on the curve, handle, node
    o.lines[1] = Line { flags: vec![0x10, 0x40, 0x100, 0x40, 0x10], ..line("outline", &round, false) };
    let on = |t: f64| ((3.0 * t * t * (1.0 - t) * 45.0 + t.powi(3) * 100.0).round() as i16, ((3.0 * t * t * (1.0 - t) + t.powi(3)) * 100.0).round() as i16);
    o.lines[0] = line("stitches", &(0..=8).map(|k| on(f64::from(k) / 8.0)).collect::<Vec<_>>(), false);
    assert_eq!(objects(&[o])[0].path.as_deref(), Some("M 0,0 C 0,0 4.5,-10 10,-10"));
}

#[test]
fn cuts_stops_and_a_second_thread() {
    let mut marked = moved(run(), 205);
    marked.lines[0].flags[0] = 2;
    let mut two = built("edge", vec![line("stitches", &[(410, 0), (430, 0), (450, 0), (450, 0), (430, 9), (410, 0)], false)], vec![]);
    two.lines[0].flags[3] = 1;
    two.threads.push(red());
    // the same color, but the machine has to stop: fabric goes on
    let mut place = moved(run(), 420);
    place.threads[0].1.push(("applique", whole(1)));
    let doc = read(&design(&[run(), marked, two, place, moved(run(), 625), moved(run(), 900)])).unwrap();
    let made = doc.objects.as_ref().unwrap();
    assert_eq!(made.iter().map(|o| o.after.unwrap()).collect::<Vec<_>>(), [After::Trim, After::Auto, After::Auto, After::Auto, After::Stop, After::Trim, After::Auto]);
    assert_eq!(made.iter().map(|o| o.thread.as_deref().unwrap()).collect::<String>(), "t1t1t1t2t1t1t1");
}

#[test]
fn a_new_color_after_fabric_is_one_stop() {
    let mut place = run();
    place.threads[0].1.push(("applique", whole(1)));
    let mut next = moved(run(), 5);
    next.threads = vec![red()];
    let doc = read(&design(&[place, next])).unwrap();
    let made = doc.objects.as_ref().unwrap();
    assert_ne!(made[0].thread, made[1].thread);
    assert_ne!(made[0].after, Some(After::Stop)); // the change of color already stops the machine
}

#[test]
fn letters_with_a_limit_stay_closed() {
    let limited = with(column(), "DRM0", whole(8));
    let e = read(&design(std::slice::from_ref(&limited))).unwrap_err();
    assert!(e.contains("stays closed"), "{e}");
    let free = with(run(), "DRM0", whole(0));
    // the limit can also be in the note about the publisher
    let note = |limit| list(&[("Text", words("Copyright 2020 by Somebody")), ("DRM0", whole(limit))]);
    let doc = read(&design(&[free.clone(), limited, with(run(), "(c)", note(8)), with(run(), "(c)", note(0))])).unwrap();
    assert_eq!(doc.objects.as_ref().unwrap().len(), 2);
    assert_eq!(codes(&doc), [("protected-part", Some(2)), ("copyright", None)]);
    let (p, w) = payload(&[(vec![free], vec![("DRM_No_CTO", whole(1))])]);
    let size = p.len();
    assert!(read(&packed(&p, w, size)).unwrap_err().contains("stays closed"));
}

#[test]
fn text_and_things_that_are_not_sewn() {
    let guide = built("line", vec![line("outline", &[(0, 0), (90, 0)], false)], vec![]);
    let empty = Built { lines: vec![line("stitches", &[], false), line("outline", &bar(0, 90), true)], ..column() };
    let picture = Built { pictures: vec![[3, 2], [0, 0]], ..run() };
    let (p, w) = payload(&[(vec![guide, empty, picture], vec![("text", words("Hello"))])]);
    let size = p.len();
    let doc = read(&packed(&p, w, size)).unwrap();
    assert_eq!(doc.objects.as_ref().unwrap().len(), 1);
    assert_eq!(codes(&doc), [("text-became-shapes", Some(1)), ("without-stitches", Some(1))]);
}

#[test]
fn other_and_broken_files() {
    assert!(read(b"PK\x03\x04").unwrap_err().contains("not an Embrilliance design"));
    assert!(read(&design(&[])).unwrap_err().contains("nothing in this design"));
    let good = design(&[column(), fill(), run()]);
    let mut older = good.clone();
    older[14] = b'4';
    assert!(read(&older).unwrap_err().contains("version 14"));
    // cut off or changed anywhere: a message, never a crash
    for i in (0..good.len()).step_by(7) {
        assert!(read(&good[..i]).is_err());
        let mut bad = good.clone();
        bad[i] ^= 0x41;
        let _ = read(&bad);
    }
}

/// Inside, where no checksum helps.
#[test]
fn broken_insides() {
    let (p, _) = payload(&[(vec![column(), fill(), run()], vec![])]);
    for i in (0..p.len()).step_by(p.len() / 400 + 1) {
        for v in [0, 1, 0x7f, 0x80, 0xff] {
            let (mut p, w) = payload(&[(vec![column(), fill(), run()], vec![])]);
            p[i] = v;
            let size = p.len();
            let _ = read(&packed(&p, w, size));
        }
    }
}

#[test]
fn a_small_file_cannot_fill_the_memory() {
    let zeros = vec![0; 3 << 20];
    // says less than there is, more than there is, and more than is allowed
    for size in [10, zeros.len() + 1, file::MOST + 1, u32::MAX as usize] {
        assert!(file::parse(&packed(&zeros, Writer::default(), size)).is_err());
    }
    // three million empty objects
    let many = [number(1), number(zeros.len() / 16), zeros].concat();
    let size = many.len();
    assert!(file::parse(&packed(&many, Writer::default(), size)).is_err());
}

/// Without a pattern the stitches go all the way across, whatever the length to split at says.
#[test]
fn satins_without_a_pattern_are_not_split() {
    let sewn = |points: &[P], pattern: i32| {
        let mut o = with(with(column(), "SL", part(20.0)), "Pat", whole(pattern));
        o.lines[0] = line("stitches", points, false);
        setting(&objects(&[o])[0]).split_mm.clone()
    };
    let across = zigzag(0, 120);
    let halves: Vec<P> = across.windows(2).flat_map(|w| [w[0], ((w[0].0 + w[1].0) / 2, 15)]).chain(across.last().copied()).collect();
    assert_eq!(sewn(&across, 0), None);
    assert_eq!(sewn(&halves, 1), Some(Size::Fixed(2.0)));
    // the stitches know better than the setting
    assert_eq!(sewn(&across, 1), None);
    // too narrow to see it
    let narrow = |pattern| setting(&objects(&[with(column(), "Pat", whole(pattern))])[0]).split_mm.clone();
    assert_eq!((narrow(0), narrow(1)), (None, Some(Size::Fixed(7.0))));
}

/// Letters for foam: rows of stitches at both ends that cut it. They aren't in the settings, so they stay stitches, and the satin has no other underlay.
#[test]
fn underlay_beyond_its_settings_stays() {
    let ends: Vec<P> = (0..40).flat_map(|k| [(if k < 20 { 0 } else { 100 }, k % 20), (if k < 20 { 20 } else { 120 }, k % 20)]).collect();
    let count = ends.len() as i32;
    let mut o = with(with(column(), "ulstcnt", whole(count)), "ER", whole(0));
    o.lines[0] = line("stitches", &[&ends[..], &zigzag(0, 120)].concat(), false);
    let doc = read(&design(&[o])).unwrap();
    let made = doc.objects.as_ref().unwrap();
    assert_eq!(made.iter().map(|o| o.kind).collect::<Vec<_>>(), [ObjectKind::Manual, ObjectKind::Satin]);
    assert_eq!((made[0].points.len(), underlay(&made[1]).len()), (ends.len(), 0));
    assert!(codes(&doc).contains(&("underlay-as-stitches", Some(1))));
}

// From here on: what is written. Read again, it has to say the same.

fn document(objects: Vec<Object>) -> Document {
    let mut doc = Document::design("test");
    let thread = |id: &str, hex: &str| Thread { id: id.into(), hex: hex.into(), ..Default::default() };
    doc.palette = vec![Thread { name: Some("Sky".into()), brand: Some("Some Thread".into()), code: Some("1234".into()), ..thread("t1", "#3366cc") }, thread("t2", "#cc0000")];
    let named = |(i, o): (usize, Object)| Object { id: format!("o{}", i + 1), thread: o.thread.clone().or(Some("t1".into())), ..o };
    doc.objects = Some(objects.into_iter().enumerate().map(named).collect());
    doc
}
fn there_and_back(doc: &Document) -> (Document, Vec<Warning>) {
    let (data, warnings) = write(doc).unwrap();
    (read(&data).unwrap(), warnings)
}
fn fixed(v: f64) -> Option<Size> {
    Some(Size::Fixed(v))
}
fn bar_with(stitch: Stitch, underlay: Vec<Underlay>) -> Object {
    let rails = Some(["M 0,0 C 10,-3 20,-3 30,0".to_string(), "M 0,4 C 10,1 20,1 30,4".into()]);
    Object { kind: ObjectKind::Satin, rails, stitch: Some(stitch), underlay: Some(Underlays::List(underlay)), ..Default::default() }
}
fn field(underlay: Vec<Underlay>) -> Object {
    let areas = vec![Area { outline: "M 0,10 L 30,10 L 30,30 L 0,30 Z".into(), holes: vec!["M 10,15 L 20,15 L 20,25 L 10,25 Z".into()] }];
    let stitch = Some(Stitch { spacing_mm: fixed(0.25), length_mm: fixed(3.5), angle_deg: Some(30.0), stagger: Some(3), pull_mm: Some([0.2; 2]), ..Default::default() });
    Object { kind: ObjectKind::Fill, areas, stitch, underlay: Some(Underlays::List(underlay)), ..Default::default() }
}
fn way(d: &str, stitch: Stitch) -> Object {
    Object { kind: ObjectKind::Run, path: Some(d.into()), stitch: Some(Stitch { length_mm: fixed(2.0), ..stitch }), ..Default::default() }
}

#[test]
fn settings_come_back_as_they_were_written() {
    let edge = Underlay { kind: UnderlayKind::Edge, inset_mm: Some(0.5), length_mm: Some(2.0), ..Default::default() };
    let zigzag = Underlay { kind: UnderlayKind::Zigzag, inset_mm: Some(0.5), spacing_mm: fixed(3.0), repeats: Some(2), ..Default::default() };
    let rows = Underlay { kind: UnderlayKind::Rows, inset_mm: Some(0.5), spacing_mm: fixed(1.5), angle_deg: Some(120.0), ..Default::default() };
    let satin = Stitch { spacing_mm: fixed(0.45), pull_mm: Some([0.2; 2]), short_stitch_inset: Some(0.0), ..Default::default() };
    let doc = document(vec![bar_with(satin, vec![edge.clone(), zigzag]), field(vec![Underlay { length_mm: None, ..edge }, rows]), way("M 0,40 L 30,40 L 30,50", Stitch::default())]);
    let (back, warnings) = there_and_back(&doc);
    assert_eq!(warnings, []);
    assert_eq!(back.palette[0], doc.palette[0]);
    assert_eq!(back.hoop_mm, Some([100.0, 100.0]), "the smallest one it fits in");
    let (old, new) = (doc.objects.unwrap(), back.objects.unwrap());
    assert_eq!(new.iter().map(|o| o.kind).collect::<Vec<_>>(), [ObjectKind::Satin, ObjectKind::Fill, ObjectKind::Run]);
    for (a, b) in old.iter().zip(&new) {
        let (s, t) = (setting(a), setting(b));
        assert_eq!((&s.spacing_mm, &s.length_mm, s.angle_deg, s.stagger, s.pull_mm), (&t.spacing_mm, &t.length_mm, t.angle_deg, t.stagger, t.pull_mm));
    }
    assert_eq!(setting(&new[0]).short_stitch_inset, Some(0.0));
    assert_eq!(underlay(&old[0]), underlay(&new[0]));
    assert_eq!(underlay(&old[1]), underlay(&new[1]));
    // the middle of the design is at 0,0 now
    assert_eq!(new[1].areas[0].holes.len(), 1);
    let [x, y] = setting_out(&new[1].areas[0].outline)[0];
    assert!((x + 15.0).abs() < 0.3 && (y + 14.0).abs() < 1.5, "{x} {y}");
}

fn setting_out(d: &str) -> Vec<Point> {
    plugin_common::geometry::parse(d, plugin_common::geometry::Matrix::scale(1.0, 1.0)).unwrap()[0].nodes()
}

#[test]
fn the_stitches_are_the_ones_that_were_sewn() {
    let doc = document(vec![bar_with(Stitch::default(), vec![]), Object { after: Some(After::Trim), ..way("M 0,40 L 30,40", Stitch::default()) }, way("M 30,41 L 60,41", Stitch::default())]);
    let sewn = embroidery_sew::sew(&doc);
    let page = file::parse(&write(&doc).unwrap().0).unwrap();
    let objects = &page.designs[0].objects;
    assert_eq!(objects.len(), 3);
    let first = |o: &file::Object| o.path("stitches").unwrap().points[0];
    let off = [0, 1].map(|i| sewn.parts[0].needles[0].at[i] - first(&objects[0])[i]);
    for (o, part) in objects.iter().zip(&sewn.parts) {
        let points = &o.path("stitches").unwrap().points;
        assert_eq!(points.len(), part.needles.len());
        assert!(points.iter().zip(&part.needles).all(|(p, n)| file::far([p[0] + off[0], p[1] + off[1]], n.at) < 0.04));
    }
    let cut = |k: usize| objects[k].path("stitches").unwrap().flags[0] & file::CUT_BEFORE != 0;
    assert_eq!([cut(0), cut(1), cut(2)], [false, true, true]);
}

#[test]
fn lines_and_how_often_they_are_sewn() {
    let line = |bean, repeats| way("M 0,0 L 20,0", Stitch { bean, repeats, ..Default::default() });
    let list = vec![line(None, None), line(None, Some(2)), line(Some(1), None), line(Some(2), None)];
    for o in list {
        let (back, warnings) = there_and_back(&document(vec![o.clone()]));
        let new = back.objects.unwrap();
        assert_eq!((new.len(), setting(&new[0]).bean, setting(&new[0]).repeats, warnings.len()), (1, setting(&o).bean, setting(&o).repeats, 0));
    }
    let warned = there_and_back(&document(vec![line(None, Some(3))])).1;
    assert_eq!(warned[0].code, "only-in-stitches");
}

#[test]
fn a_line_with_a_width_and_a_ring_come_back_as_satins() {
    let border = Object { kind: ObjectKind::Satin, center: Some("M 0,0 L 30,0".into()), width_mm: Some(3.0), stitch: Some(Stitch { spacing_mm: fixed(0.4), ..Default::default() }), underlay: Some(Underlays::List(vec![])), ..Default::default() };
    let ring = |r: f64| {
        let k = 0.5523 * r;
        format!("M {r},0 C {r},{k} {k},{r} 0,{r} C -{k},{r} -{r},{k} -{r},0 C -{r},-{k} -{k},-{r} 0,-{r} C {k},-{r} {r},-{k} {r},0 Z")
    };
    let wreath = Object { kind: ObjectKind::Satin, rails: Some([ring(12.0), ring(9.0)]), stitch: Some(Stitch { spacing_mm: fixed(0.4), ..Default::default() }), underlay: Some(Underlays::List(vec![])), ..Default::default() };
    for (o, width) in [(border, Some(3.0)), (wreath, None)] {
        let new = there_and_back(&document(vec![o])).0.objects.unwrap();
        assert_eq!((new.len(), new[0].kind, new[0].width_mm), (1, ObjectKind::Satin, width));
    }
}

#[test]
fn a_fill_of_several_areas_becomes_several_fills() {
    let mut o = field(vec![]);
    o.areas.push(Area { outline: "M 50,10 L 60,10 L 60,20 L 50,20 Z".into(), holes: vec![] });
    let new = there_and_back(&document(vec![o])).0.objects.unwrap();
    assert_eq!(new.iter().map(|o| (o.kind, o.areas.len())).collect::<Vec<_>>(), [(ObjectKind::Fill, 1); 2]);
}

#[test]
fn stops_without_another_color() {
    let line = |y: f64, thread: &str, after| Object { after, thread: Some(thread.into()), ..way(&format!("M 0,{y} L 20,{y}"), Stitch::default()) };
    let stop = Some(After::Stop);
    let doc = document(vec![line(0.0, "t1", stop), line(5.0, "t1", stop), line(10.0, "t1", None), line(15.0, "t2", stop), line(20.0, "t1", None)]);
    let page = file::parse(&write(&doc).unwrap().0).unwrap();
    let roles: Vec<u32> = page.designs[0].objects.iter().map(|o| o.threads[0].applique).collect();
    assert_eq!(roles, [1, 2, 0, 0, 0], "a new color stops the machine by itself");
    let after: Vec<bool> = there_and_back(&doc).0.objects.unwrap().iter().map(|o| o.after == stop).collect();
    assert_eq!(after[..3], [true, true, false]);
}

#[test]
fn what_the_file_cannot_say_is_told() {
    let codes = |o: Object| there_and_back(&document(vec![o])).1.into_iter().map(|w| (w.code, w.severity)).collect::<Vec<_>>();
    let only = [("only-in-stitches".to_string(), Severity::Changed)];
    assert_eq!(codes(bar_with(Stitch { pull_mm: Some([0.0, 0.4]), ..Default::default() }, vec![])), only);
    assert_eq!(codes(bar_with(Stitch { pull_percent: Some([5.0; 2]), ..Default::default() }, vec![])), only);
    assert_eq!(codes(bar_with(Stitch::default(), vec![Underlay { kind: UnderlayKind::Center, ..Default::default() }])), only);
    assert_eq!(codes(field(vec![Underlay { kind: UnderlayKind::Rows, angle_deg: Some(10.0), ..Default::default() }])), only);
    let mut graded = field(vec![]);
    graded.stitch.as_mut().unwrap().spacing_end_mm = Some(1.0);
    assert_eq!(codes(graded), only);
    let mut round = field(vec![]);
    round.stitch.as_mut().unwrap().rows = Some(Rows::Round);
    assert_eq!(codes(round)[0].0, "rows-became-straight");
}

#[test]
fn what_cannot_be_written_says_why() {
    let error = |doc: &Document| write(doc).unwrap_err();
    assert!(error(&document(vec![])).contains("nothing"));
    assert!(error(&document(vec![way("M 0,0 L 2000,0", Stitch::default())])).contains("too large"));
    assert!(error(&Document { kind: Kind::Font, ..Document::design("test") }).contains("font"));
}

/// Names of people, computers and folders have no place in a file someone passes on.
#[test]
fn nothing_about_the_writer_is_in_the_file() {
    let data = write(&document(vec![bar_with(Stitch::default(), vec![])])).unwrap().0;
    let readable: String = data.iter().take(260).map(|b| if b.is_ascii_graphic() { char::from(*b) } else { ' ' }).collect();
    let names: Vec<&str> = readable.split_whitespace().filter(|w| w.len() > 4).take(7).collect();
    assert_eq!(names, ["BRITONLEAPBE015BE", "IDMDTL", "stitches", "colors", "needles", "width", "height"]);
}

/// The hoop has to hold the design where it lies, and the corners in the file are measured from the middle of the hoop.
#[test]
fn a_design_away_from_the_middle_gets_a_hoop_it_fits_in() {
    let written = |away: Option<Point>| {
        let mut doc = document(vec![way("M 0,0 L 80,0 L 80,60", Stitch::default())]);
        doc.hoop_center = away.map(|v| [40.0 - v[0], 30.0 - v[1]]);
        let (bytes, warnings) = crate::write::write(&doc).unwrap();
        assert!(warnings.iter().all(|w| w.code != "place-lost"), "{warnings:?}");
        let page = file::parse(&bytes).unwrap();
        (page.hoop, read(&bytes).unwrap().hoop_center.is_some())
    };
    assert_eq!(written(None), (Some([100.0, 100.0]), false));
    assert_eq!(written(Some([0.0, 25.0])), (Some([130.0, 180.0]), true));
    assert_eq!(written(Some([40.0, 0.0])), (Some([160.0, 260.0]), true));
}
