//! From the bytes of a `.be` file to its designs. The layout is described in `FORMAT.md`.
//!
//! These files come from strangers, so every count and length is checked against what is left, and unpacking stops at a limit.

use bzip2::read::BzDecoder;
use embroidery_intent::Point;
use std::collections::HashMap;
use std::io::Read;

const TOO_SHORT: &str = "the file ends too early; is it complete?";
const DAMAGED: &str = "this design can't be read; is the file damaged?";
const MAGIC: &[u8] = b"BRITONLEAPBE";
const HEAD: usize = 18;
/// The only version there were samples of.
pub const VERSION: u16 = 15;
const LIST: &[u8] = b"IDMDTL";
/// The place of the table of names is stored mixed with this.
pub const PLACE: u32 = 0xffff_fff0;
/// The packed part is stored without these first bytes.
pub const PACKED: &[u8; 4] = b"BZh9";
/// More than this isn't unpacked. The largest sample needs 23 MB, nearly all of it a picture.
pub const MOST: usize = 64 << 20;
/// Objects, paths and threads. No sample has more than a few thousand.
const MOST_PARTS: usize = 200_000;
const PICTURE: &[u8] = b"BBitmap\x01\0";
const PICTURE_END: usize = 52;
/// Coordinates are in quarters of 0.1 mm.
const UNITS: f64 = 40.0;

/// Bits of a point.
pub const COLOR_CHANGE: u32 = 1;
pub const CUT_BEFORE: u32 = 2;
const NODE: u32 = 0x30;
const HANDLE: u32 = 0x40;
/// A point on a curve, worked out by the program. The curve itself is there too.
const ON_CURVE: u32 = 0x100;

#[derive(Debug, Clone, Default)]
pub struct Tags(HashMap<String, Vec<u8>>);

impl Tags {
    /// Older versions of the program wrote some names in other case.
    fn get(&self, name: &str) -> Option<&Vec<u8>> {
        self.0.get(name).or_else(|| self.0.iter().filter(|t| t.0.eq_ignore_ascii_case(name)).min().map(|t| t.1))
    }
    /// The first of these names that is there. Whole numbers and fractions look the same in the file; tiny fractions are whole numbers.
    pub fn number(&self, names: &[&str]) -> Option<f64> {
        let bytes: [u8; 4] = names.iter().find_map(|n| self.get(n))?.as_slice().try_into().ok()?;
        let whole = i32::from_le_bytes(bytes);
        let value = if whole.abs() < 100_000 { f64::from(whole) } else { f64::from(f32::from_le_bytes(bytes)) };
        (value.is_finite() && value.abs() < 1e6).then_some(value)
    }
    pub fn text(&self, name: &str) -> Option<String> {
        let bytes = self.get(name)?.split(|b| *b == 0).next()?;
        let text = String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|b| char::from(*b)).collect());
        let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    }
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    /// What the publisher of a font allows is noted on every letter made with it. Anything but 0 is a limit.
    fn is_restricted(&self) -> bool {
        self.0.iter().any(|(name, v)| if name.starts_with("DRM") { v.iter().any(|b| *b != 0) } else { name == "(c)" && limits_inside(v) })
    }
    /// The first text with a copyright in the note about the publisher.
    pub fn copyright(&self) -> Option<String> {
        let note = self.0.get("(c)")?;
        let at = note.windows(9).position(|w| w == b"Copyright")?;
        let text: String = note[at..].iter().take(120).take_while(|b| (32..127).contains(*b)).map(|b| char::from(*b)).collect();
        Some(text.trim().to_string())
    }
}

/// The note about a publisher is a list of its own, with the same marks.
fn limits_inside(note: &[u8]) -> bool {
    (0..note.len()).filter(|&i| note[i..].starts_with(b"DRM")).any(|i| {
        let mut rest = Data(&note[i..]);
        let Some(name) = rest.0.iter().take(40).position(|b| *b == 0) else { return true };
        rest.take(name + 1);
        let value = rest.number().and_then(|n| rest.take(n as usize));
        value.is_none_or(|v| v.iter().any(|b| *b != 0))
    })
}

#[derive(Debug, Clone, Default)]
pub struct Path {
    pub kind: String,
    pub closed: bool,
    /// In mm, y down.
    pub points: Vec<Point>,
    pub flags: Vec<u32>,
}

/// One piece of an outline: start, its handle, the handle of the end, end.
pub type Piece = [Point; 4];

impl Path {
    /// The outline as curves and lines.
    pub fn pieces(&self) -> Vec<Piece> {
        let mut out = vec![];
        let mut first: Option<(Point, Vec<Point>)> = None; // and the handles that stand before it
        let mut last: Option<Point> = None;
        let mut handles: Vec<Point> = vec![];
        let piece = |a: Point, h: &[Point], b: Point| match *h {
            [c, d] => [a, c, d, b],
            [c] if far(a, c) <= far(c, b) => [a, c, b, b],
            [c] => [a, a, c, b],
            _ => [a, a, b, b],
        };
        for (p, f) in self.points.iter().zip(&self.flags) {
            if f & ON_CURVE != 0 && f & NODE == 0 {
                continue;
            }
            // one that stands exactly on or beside a node can have the bits of a node too
            if f & HANDLE != 0 {
                handles.push(*p);
                continue;
            }
            match last {
                Some(a) => out.push(piece(a, &handles, *p)),
                None => first = Some((*p, handles.clone())),
            }
            handles.clear();
            last = Some(*p);
        }
        if let (true, Some(a), Some((b, before))) = (self.closed, last, first) {
            handles.extend(before);
            if far(a, b) > 1e-6 {
                out.push(piece(a, &handles, b));
            }
        }
        out.retain(|p| p.iter().any(|q| far(*q, p[0]) > 1e-6));
        out
    }
}

pub fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Thread {
    pub hex: String,
    pub name: Option<String>,
    pub brand: Option<String>,
    pub code: Option<String>,
    /// 1: a line that shows where a piece of fabric goes, 2: the line that holds it.
    pub applique: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Object {
    pub paths: Vec<Path>,
    pub threads: Vec<Thread>,
    pub tags: Tags,
}

impl Object {
    pub fn path(&self, kind: &str) -> Option<&Path> {
        self.paths.iter().find(|p| p.kind.eq_ignore_ascii_case(kind))
    }
}

#[derive(Debug, Default)]
pub struct Design {
    pub objects: Vec<Object>,
    pub tags: Tags,
    /// Parts of fonts whose publisher limits what may be done with them. Nothing of them is read.
    pub restricted: u32,
}

#[derive(Debug, Default)]
pub struct Page {
    pub designs: Vec<Design>,
    pub hoop: Option<Point>,
}

#[derive(Clone, Copy)]
struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(part)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn number(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }
    fn block(&mut self) -> Option<&'a [u8]> {
        let n = self.number()?;
        self.take(n.try_into().ok()?)
    }
    fn expect(&mut self, what: &[u8]) -> Option<()> {
        (self.take(what.len())? == what).then_some(())
    }
    /// A list with its names written out.
    fn list(&mut self) -> Option<Vec<(String, &'a [u8])>> {
        self.expect(LIST)?;
        let count = self.number()?;
        (0..count).map(|_| Some((text(self.block()?), self.block()?))).collect()
    }
    /// A list with numbers instead of names.
    fn tags(&mut self, names: &HashMap<u16, String>) -> Option<Tags> {
        let count = self.number()?;
        let mut out = HashMap::new();
        for _ in 0..count {
            let length = self.number()?;
            let name = names.get(&u16::from_le_bytes(self.array()?)).filter(|n| n.len() + 1 == length as usize)?;
            out.insert(name.clone(), self.block()?.to_vec());
        }
        Some(Tags(out))
    }
}

fn text(bytes: &[u8]) -> String {
    bytes.iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect()
}

/// The numbers the body is mixed with: three shift registers that hold each other back. They start from the place of the table and the
/// version, both in the file itself; no key is involved. Mixing twice changes nothing.
pub fn mix(place: u32, version: u16, body: &mut [u8]) {
    let (p, v) = (place.to_le_bytes().map(u32::from), version.to_le_bytes().map(u32::from));
    let mut a = p[0] << 11 | p[1] << 3 | p[2] >> 5;
    let mut b = (p[2] << 17 | p[3] << 9 | v[0] << 5 | v[1] >> 7) & 0x3f_ffff;
    let mut c = (v[1] << 15 | v[0] << 8 | v[1]) & 0x7f_ffff;
    let next = |r: u32, taps: [u32; 4], size: u32| (r << 1 | taps.iter().fold(0, |x, t| x ^ r >> t) & 1) & ((1 << size) - 1);
    for byte in body {
        let mut mask = 0;
        for _ in 0..8 {
            let votes = [a >> 9 & 1, b >> 11 & 1, c >> 11 & 1];
            let most = u32::from(votes.iter().sum::<u32>() >= 2);
            if votes[0] == most {
                a = next(a, [18, 17, 16, 13], 19);
            }
            if votes[1] == most {
                b = next(b, [21, 20, 16, 12], 22);
            }
            if votes[2] == most {
                c = next(c, [22, 21, 18, 17], 23);
            }
            mask = mask << 1 | ((a ^ b ^ c) & 1) as u8;
        }
        *byte ^= mask;
    }
}

pub fn parse(data: &[u8]) -> Result<Page, String> {
    if !data.starts_with(MAGIC) {
        return Err("this is not an Embrilliance design".into());
    }
    let version = data.get(MAGIC.len()..MAGIC.len() + 3).and_then(|v| std::str::from_utf8(v).ok()).and_then(|v| v.parse::<u16>().ok());
    if version != Some(VERSION) {
        return Err(format!("this file has version {}; only version {VERSION} can be read", version.map_or("?".into(), |v| v.to_string())));
    }
    let mut rest = Data(data.get(HEAD..).ok_or(TOO_SHORT)?);
    rest.list().ok_or(TOO_SHORT)?;
    let start = data.len() - rest.0.len();
    let end = rest.0.len().checked_sub(4).ok_or(TOO_SHORT)?;
    let place = u32::from_le_bytes(rest.0[end..].try_into().map_err(|_| TOO_SHORT)?) ^ PLACE;
    let mut body = rest.0[..end].to_vec();
    let table = usize::try_from(place).ok().and_then(|p| p.checked_sub(start)).filter(|t| *t < body.len()).ok_or(TOO_SHORT)?;
    mix(place, VERSION, &mut body);
    let names = names(Data(&body[table..])).ok_or(DAMAGED)?;
    let mut rest = Data(&body[..table]);
    let about = rest.tags(&names).ok_or(DAMAGED)?;
    let size = rest.number().and_then(|n| usize::try_from(n).ok()).ok_or(DAMAGED)?;
    let designs = unpack(rest.0, size)?;
    let designs = designs_in(Data(&designs), &names).ok_or(DAMAGED)?;
    Ok(Page { designs, hoop: hoop(&about) })
}

fn names(mut d: Data) -> Option<HashMap<u16, String>> {
    let list = d.list()?;
    list.into_iter().map(|(name, n)| Some((u16::from_le_bytes(n.try_into().ok()?), name))).collect()
}

fn unpack(packed: &[u8], size: usize) -> Result<Vec<u8>, String> {
    if size > MOST {
        return Err("this design is too large to be read".into());
    }
    let mut out = vec![];
    // One byte more than promised, so the end is reached and its checksum is compared.
    BzDecoder::new(PACKED.chain(packed)).take(size as u64 + 1).read_to_end(&mut out).map_err(|_| DAMAGED)?;
    if out.len() == size { Ok(out) } else { Err(DAMAGED.into()) }
}

fn hoop(about: &Tags) -> Option<Point> {
    let list = Data(about.0.get("hoop")?).list()?;
    let size = |name: &str| list.iter().find(|i| i.0 == name).and_then(|i| Some(f64::from(f32::from_le_bytes(i.1.try_into().ok()?)) / 10.0));
    let both = [size("Width")?, size("Height")?];
    both.iter().all(|v| (10.0..3000.0).contains(v)).then_some(both)
}

/// How many of the coming things there are. All together there can't be too many: even an empty one takes memory.
fn count(d: &mut Data, left: &mut usize) -> Option<usize> {
    let n = usize::try_from(d.number()?).ok()?;
    *left = left.checked_sub(n)?;
    Some(n)
}

fn designs_in(mut d: Data, names: &HashMap<u16, String>) -> Option<Vec<Design>> {
    let mut left = MOST_PARTS;
    let mut out = vec![];
    for _ in 0..count(&mut d, &mut left)? {
        let many = count(&mut d, &mut left)?;
        let mut design = Design::default();
        for _ in 0..many {
            match object(&mut d, names, &mut left)? {
                Some(o) => design.objects.push(o),
                None => design.restricted += 1,
            }
        }
        design.tags = d.tags(names)?;
        if design.tags.is_restricted() {
            design.restricted += design.objects.len() as u32;
            design.objects.clear();
        }
        out.push(design);
    }
    Some(out)
}

/// `None` inside: a part that stays closed. What it looks like isn't even worked out.
fn object(d: &mut Data, names: &HashMap<u16, String>, left: &mut usize) -> Option<Option<Object>> {
    let mut paths = vec![];
    for _ in 0..count(d, left)? {
        let n = usize::try_from(d.number()?).ok()?;
        // unknown, flags, steps to the right, steps up, always 0
        paths.push((n, d.take(n.checked_mul(14)?)?, d.tags(names)?));
    }
    let threads = (0..count(d, left)?).map(|_| thread(d, names)).collect::<Option<_>>()?;
    for _ in 0..count(d, left)? {
        d.expect(PICTURE)?;
        let pixels = (d.number()? as usize).checked_mul(d.number()? as usize)?;
        d.take(pixels.checked_mul(4)?.checked_add(if pixels > 0 { 4 } else { 0 } + PICTURE_END)?)?;
        d.list()?;
    }
    let tags = d.tags(names)?;
    if tags.is_restricted() {
        return Some(None);
    }
    Some(Some(Object { paths: paths.into_iter().map(path).collect(), threads, tags }))
}

fn path((n, bytes, tags): (usize, &[u8], Tags)) -> Path {
    let short = |k: usize, i: usize| i64::from(i16::from_le_bytes([bytes[(8 + 2 * k) * n + 2 * i], bytes[(8 + 2 * k) * n + 2 * i + 1]]));
    let flags = bytes[4 * n..8 * n].as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    let (mut x, mut y) = (0, 0);
    let points = (0..n).map(|i| {
        x += short(0, i);
        y += short(1, i);
        [x as f64 / UNITS, -y as f64 / UNITS]
    });
    let points = points.collect();
    Path { kind: tags.text("sTyp").unwrap_or_default(), closed: tags.number(&["closed", "Closed"]).is_some_and(|v| v != 0.0), points, flags }
}

fn thread(d: &mut Data, names: &HashMap<u16, String>) -> Option<Thread> {
    d.expect(b"v1")?;
    let [r, g, b, _] = d.array()?;
    let name = text(d.block()?);
    // a thread is either followed by a list with numbers or by one with names
    let tags = if d.0.starts_with(LIST) {
        Tags(d.list()?.into_iter().map(|(k, v)| (k, v.to_vec())).collect())
    } else {
        d.tags(names)?
    };
    Some(Thread {
        hex: format!("#{r:02x}{g:02x}{b:02x}"),
        name: tags.text("Name").or(Some(name).filter(|n| !n.is_empty())),
        brand: tags.text("Maker"),
        code: tags.text("otherID").or(tags.text("ThreadNumber")),
        applique: tags.number(&["applique"]).filter(|v| (1.0..=2.0).contains(v)).unwrap_or(0.0) as u32,
    })
}
