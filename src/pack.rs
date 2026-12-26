//! Puts a design into the bytes of a `.be` file. Everything in it is made here; `FORMAT.md` describes it.

use crate::file::{mix, Path, Thread, LIST, MAGIC, PACKED, PLACE, UNITS, VERSION};
use bzip2::read::BzEncoder;
use bzip2::Compression;
use embroidery_intent::Point;
use std::io::Read;

pub enum Value {
    Whole(u32),
    Part(f64),
    Text(String),
    Bytes(Vec<u8>),
}
pub type Tags = Vec<(&'static str, Value)>;

/// One object: its paths, the thread it is sewn with, its settings.
pub struct Item {
    pub paths: Vec<Path>,
    pub thread: Thread,
    pub tags: Tags,
}

pub struct Sheet {
    pub name: String,
    pub items: Vec<Item>,
    /// How many needle points and threads there are, for the list at the start of the file.
    pub stitches: usize,
    pub colors: usize,
    /// The design's lowest and highest corner, in mm from the middle of the hoop.
    pub corners: [Point; 2],
    /// In mm.
    pub hoop: [u32; 2],
}

/// A step from one point to the next has 16 bits.
const FARTHEST: f64 = i16::MAX as f64 / UNITS / 2.0;

impl Value {
    fn bytes(&self) -> Vec<u8> {
        match self {
            Value::Whole(v) => v.to_le_bytes().into(),
            Value::Part(v) => (*v as f32).to_le_bytes().into(),
            Value::Text(t) if t.is_empty() => vec![],
            // a zero byte would end the text
            Value::Text(t) => t.bytes().filter(|b| *b != 0).chain([0]).collect(),
            Value::Bytes(b) => b.clone(),
        }
    }
}

fn number(n: usize) -> [u8; 4] {
    u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes()
}

fn block(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend(number(bytes.len()));
    out.extend(bytes);
}

/// A list with its names written out.
fn list(items: &[(&str, Value)]) -> Vec<u8> {
    let mut out = LIST.to_vec();
    out.extend(number(items.len()));
    for (name, value) in items {
        block(&mut out, &Value::Text((*name).into()).bytes());
        block(&mut out, &value.bytes());
    }
    out
}

/// The names that are used so far; lists only have their numbers.
#[derive(Default)]
struct Names(Vec<&'static str>);

impl Names {
    fn tags(&mut self, out: &mut Vec<u8>, tags: &[(&'static str, Value)]) {
        out.extend(number(tags.len()));
        for (name, value) in tags {
            let k = self.0.iter().position(|n| n == name).unwrap_or_else(|| {
                self.0.push(name);
                self.0.len() - 1
            });
            out.extend(number(name.len() + 1));
            out.extend((k as u16).to_le_bytes());
            block(out, &value.bytes());
        }
    }

    fn path(&mut self, out: &mut Vec<u8>, p: &Path) {
        let n = p.points.len();
        out.extend(number(n));
        out.extend(vec![0; 4 * n]);
        out.extend(p.flags.iter().flat_map(|f| f.to_le_bytes()));
        for (axis, sign) in [(0, 1.0), (1, -1.0)] {
            let mut last = 0;
            for q in &p.points {
                let at = steps(q[axis] * sign);
                out.extend(((at - last) as i16).to_le_bytes());
                last = at;
            }
        }
        out.extend(vec![0; 2 * n]);
        let mut tags = vec![("sTyp", Value::Text(p.kind.clone()))];
        if p.closed {
            tags.push(("closed", Value::Whole(1)));
        }
        if n > 0 {
            tags.push(("Size", frame(&p.points)));
        }
        self.tags(out, &tags);
    }

    fn item(&mut self, out: &mut Vec<u8>, item: &Item) {
        out.extend(number(item.paths.len()));
        item.paths.iter().for_each(|p| self.path(out, p));
        out.extend(number(1));
        out.extend(b"v1");
        out.extend(rgb(&item.thread.hex));
        out.extend([0; 5]); // the end of the color, and no name here
        let text = |v: &Option<String>| Value::Text(v.clone().unwrap_or_default());
        let mut tags = vec![("Name", text(&item.thread.name)), ("Maker", text(&item.thread.brand)), ("otherID", text(&item.thread.code))];
        if item.thread.applique > 0 {
            tags.push(("applique", Value::Whole(item.thread.applique)));
        }
        self.tags(out, &tags);
        out.extend(number(0)); // pictures
        self.tags(out, &item.tags);
    }
}

/// In 1/40 mm.
pub fn steps(mm: f64) -> i32 {
    (mm * UNITS).round() as i32
}

fn rgb(hex: &str) -> [u8; 3] {
    let v = hex.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0).to_be_bytes();
    [v[1], v[2], v[3]]
}

/// Lowest and highest corner in 0.1 mm, y up.
fn frame(points: &[Point]) -> Value {
    let mut ends = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in points {
        let [x, y] = [p[0] * 10.0, -p[1] * 10.0];
        ends = [ends[0].min(x), ends[1].min(y), ends[2].max(x), ends[3].max(y)];
    }
    let [a, b, c, d] = ends;
    Value::Bytes([a, b, 0.0, c, d, 0.0].iter().flat_map(|v| (*v as f32).to_le_bytes()).collect())
}

pub fn pack(sheet: &Sheet) -> Result<Vec<u8>, String> {
    if sheet.items.iter().flat_map(|i| &i.paths).flat_map(|p| p.points.as_flattened()).any(|v| v.is_nan() || v.abs() > FARTHEST) {
        return Err(format!("this design is too large: a .be file can hold {:.0} mm", 2.0 * FARTHEST));
    }
    let corners = || frame(&sheet.corners);
    let size = [0, 1].map(|i| sheet.corners[1][i] - sheet.corners[0][i]);
    let text = |t: &str| Value::Text(t.into());
    let mut names = Names::default();
    let mut data = number(1).to_vec();
    data.extend(number(sheet.items.len()));
    sheet.items.iter().for_each(|i| names.item(&mut data, i));
    names.tags(&mut data, &[("sTyp", text("Digitizer")), ("desname", text(&sheet.name)), ("enum", Value::Whole(1)), ("colored", Value::Whole(1)), ("Size", corners())]);

    let head = list(&[
        ("stitches", Value::Whole(sheet.stitches as u32)),
        ("colors", Value::Whole(sheet.colors as u32)),
        ("needles", Value::Whole(sheet.colors as u32)),
        ("width", Value::Part(size[0] * 10.0)),
        ("height", Value::Part(size[1] * 10.0)),
    ]);
    let mut out = [MAGIC, format!("{VERSION:03}BE\0").as_bytes(), &head].concat();
    let [w, h] = sheet.hoop;
    let hoop = list(&[
        ("Format", text("PES")),
        ("Name", Value::Text(format!("{w}mm x {h}mm"))),
        ("Width", Value::Whole(w)),
        ("Height", Value::Whole(h)),
        ("multiNdl", Value::Whole(0)),
        ("factory", Value::Whole(1)),
    ]);
    let mut body = vec![];
    names.tags(&mut body, &[
        ("hoop", Value::Bytes(hoop)),
        ("gridlines", Value::Whole(1)),
        ("metric", Value::Whole(1)),
        ("HoopWidth", Value::Whole(w * 10)),
        ("HoopHeight", Value::Whole(h * 10)),
        ("scnt", Value::Whole(1)),
        ("Size", corners()),
        ("filever", Value::Bytes(VERSION.to_le_bytes().into())),
        ("fileext", text("BE")),
    ]);
    body.extend(number(data.len()));
    let mut packed = vec![];
    BzEncoder::new(&data[..], Compression::best()).read_to_end(&mut packed).map_err(|e| e.to_string())?;
    body.extend(packed.strip_prefix(PACKED).ok_or("the packed data starts in a way that isn't known")?);
    let place = u32::try_from(out.len() + body.len()).map_err(|_| "this design is too large for a .be file")?;
    let table: Vec<(&str, Value)> = names.0.iter().enumerate().map(|(k, n)| (*n, Value::Bytes((k as u16).to_le_bytes().into()))).collect();
    body.extend(list(&table));
    mix(place, VERSION, &mut body);
    out.extend(body);
    out.extend((place ^ PLACE).to_le_bytes());
    Ok(out)
}
