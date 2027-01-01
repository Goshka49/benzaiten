//! Limits of a PDF file, before the library that reads it.
//!
//! The library starts with the list of all the pages, and finds each object with
//! the tables of the file, or searches it when they are wrong. Here, all that looks
//! like an object is read instead, wherever it is: whatever the library finds is
//! part of it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

use hayro_svg::hayro_interpret::hayro_syntax::object::{
    Array, Dict, FromBytes, MaybeRef, ObjRef, Object, ObjectIdentifier, Stream,
};
use hayro_svg::hayro_interpret::hayro_syntax::{DecryptionError, Filter, LoadPdfError, Pdf};
use typst::foundations::Bytes;

use super::nesting::{is_deep, is_deep_file};
use super::Problem;
use crate::pdf_image::decoded_size;

/// Size of the objects that are compressed together, in bytes. They stay in memory.
const MAX_PACKED: usize = 200_000_000;

/// Size of the content of one page, in bytes.
const MAX_CONTENT: usize = 250_000_000;

/// Objects of a file: the largest number that the format accepts.
const MAX_OBJECTS: usize = 8_388_607;

/// Groups of pages inside each other, and pages.
const MAX_GROUPS: u32 = 100;
const MAX_PAGES: u64 = 200_000;

/// Objects read to find those that are compressed together. Each one needs all the
/// list of its group.
const MAX_STEPS: u64 = 2_000_000_000;

/// Times that a file defines the same object, for those that say how to read others.
const MAX_VERSIONS: usize = 4;

pub(super) fn check(data: &Bytes, end: Instant) -> Result<(), Problem> {
    if is_deep_file(data) {
        return Err(Problem::TooLarge);
    }
    let mut file = File::read(data, end)?;
    file.unpack()?;
    file.check_circles()?;
    file.count_pages()?;
    let pdf = Pdf::new(Arc::new(data.clone())).map_err(|error| match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Problem::Locked,
        _ => Problem::Broken,
    })?;
    check_content(&pdf, end)
}

/// Checks the content of the pages, which is decoded to be written again.
fn check_content(pdf: &Pdf, end: Instant) -> Result<(), Problem> {
    let mut sizes: HashMap<ObjectIdentifier, usize> = HashMap::new();
    for page in pdf.pages().iter() {
        in_time(end)?;
        let mut left = MAX_CONTENT;
        let mut add = |stream: Stream| {
            let size = match sizes.get(&stream.obj_id()) {
                Some(size) => *size,
                None => {
                    let size = unpacked_size(&stream, MAX_CONTENT)?;
                    sizes.insert(stream.obj_id(), size);
                    size
                }
            };
            in_time(end)?;
            // The place of an empty one counts too.
            left = left.checked_sub(size + 100).ok_or(Problem::TooLarge)?;
            Ok(())
        };
        if let Some(stream) = page.raw().get::<Stream>("Contents") {
            add(stream)?;
        } else if let Some(streams) = page.raw().get::<Array>("Contents") {
            streams.iter::<Stream>().try_for_each(add)?;
        }
    }
    Ok(())
}

/// The most that the content of a stream takes, if it is less than `max`.
fn unpacked_size(stream: &Stream, max: usize) -> Result<usize, Problem> {
    let filters = stream.filters();
    let is_image = |filter: &Filter| {
        use Filter::{CcittFaxDecode, DctDecode, Jbig2Decode, JpxDecode};
        matches!(filter, CcittFaxDecode | DctDecode | Jbig2Decode | JpxDecode)
    };
    if filters.iter().any(is_image) {
        return Err(Problem::TooLarge);
    }
    // The most that each one can give.
    let most = filters
        .iter()
        .fold(stream.raw_data().len(), |size, filter| {
            size.saturating_mul(match filter {
                Filter::FlateDecode => 1032,
                Filter::LzwDecode => 2731,
                Filter::RunLengthDecode => 64,
                Filter::Ascii85Decode => 4,
                _ => 1,
            })
        });
    if most <= 1_000_000 {
        return Ok(most);
    }
    let size = decoded_size(stream).map_err(|_| Problem::TooLarge)?;
    if size > max {
        return Err(Problem::TooLarge);
    }
    Ok(size)
}

fn in_time(end: Instant) -> Result<(), Problem> {
    if Instant::now() > end {
        return Err(Problem::TooLarge);
    }
    Ok(())
}

/// Objects compressed together.
struct Pack {
    id: ObjectIdentifier,
    data: Vec<u8>,
    /// Number and place of each object.
    objects: Vec<(i32, usize)>,
}

/// Object that is in a pack.
struct Packed {
    pack: ObjectIdentifier,
    index: usize,
}

/// Group of pages, with all that it holds.
#[derive(Clone, Copy, Default)]
struct Group {
    pages: u64,
    height: u32,
}

struct File<'a> {
    data: &'a [u8],
    end: Instant,
    /// Where each object starts, and its content, each time that it is defined.
    objects: BTreeMap<ObjectIdentifier, Vec<(usize, usize)>>,
    /// Streams that hold other objects.
    holders: BTreeMap<ObjectIdentifier, usize>,
    /// What the tables say about the objects that are in others.
    packed: HashMap<i32, Vec<Packed>>,
    packs: HashMap<ObjectIdentifier, Vec<Pack>>,
    groups: HashMap<ObjectIdentifier, Option<Group>>,
}

impl<'a> File<'a> {
    fn read(data: &'a [u8], end: Instant) -> Result<Self, Problem> {
        let mut file = Self {
            data,
            end,
            objects: BTreeMap::new(),
            holders: BTreeMap::new(),
            packed: HashMap::new(),
            packs: HashMap::new(),
            groups: HashMap::new(),
        };
        let mut pointed: HashSet<usize> = file.pointed().collect();
        let mut entries = 0;
        let mut inside = Vec::new();
        let mut looked = 0u32;
        for at in 0..data.len() {
            if !is_number(data[at]) {
                continue;
            }
            looked += 1;
            if looked.is_multiple_of(4096) {
                in_time(end)?;
            }
            let Some((id, start)) = id_at(data, at) else {
                continue;
            };
            if at > 0 && is_number(data[at - 1]) {
                inside.push((id, at, start));
                continue;
            }
            file.add(id, (at, start), &mut pointed, &mut entries)?;
        }
        // The end of a number is another one, for a table that says so.
        for (id, at, start) in inside {
            if pointed.contains(&at) {
                file.add(id, (at, start), &mut HashSet::new(), &mut entries)?;
            }
        }
        Ok(file)
    }

    /// Places that the tables written as text give.
    fn pointed(&self) -> impl Iterator<Item = usize> + use<'a> {
        let is_used = |(_, entry): &(usize, &[u8])| {
            entry[17] == b'n'
                && entry[..10].iter().all(u8::is_ascii_digit)
                && entry[11..16].iter().all(u8::is_ascii_digit)
        };
        let entries = self.data.windows(18).enumerate().filter(is_used);
        entries.filter_map(|(_, entry)| std::str::from_utf8(&entry[..10]).ok()?.parse().ok())
    }

    /// Notes an object, and what a table of objects says.
    fn add(
        &mut self,
        id: ObjectIdentifier,
        (at, start): (usize, usize),
        pointed: &mut HashSet<usize>,
        entries: &mut usize,
    ) -> Result<(), Problem> {
        in_time(self.end)?;
        let data = self.data;
        let Some(object) = Object::from_bytes(&data[start..]) else {
            return Ok(());
        };
        self.objects.entry(id).or_default().push((at, start));
        let Object::Stream(stream) = object else {
            return Ok(());
        };
        let dict = stream.dict();
        if dict.contains_key("N") && dict.contains_key("First") {
            *self.holders.entry(id).or_default() += 1;
        }
        let Some(widths) = dict.get::<[u8; 3]>("W") else {
            return Ok(());
        };
        let widths = widths.map(usize::from);
        let Some(size) = dict.get::<u32>("Size") else {
            return Ok(());
        };
        if widths[1] > 8 {
            return Ok(());
        }
        // Entries without any size have no end.
        if widths == [0, 0, 0] {
            return Err(Problem::Circle);
        }
        unpacked_size(&stream, MAX_PACKED)?;
        let Ok(content) = stream.decoded() else {
            return Ok(());
        };
        let parts = match dict.get::<Array>("Index") {
            Some(parts) => parts.iter::<(u32, u32)>().collect(),
            None => vec![(0, size)],
        };
        let mut rest = &content[..];
        let mut take = |count: usize| rest.split_off(..count);
        for (first, count) in parts {
            for number in (0..count).map(|i| first.wrapping_add(i)) {
                let kind = match widths[0] {
                    0 => Some(1),
                    _ => take(1).map(|kind| kind[0]),
                };
                let (Some(kind), Some(place), Some(last)) =
                    (kind, take(widths[1]).map(value), take(widths[2]).map(value))
                else {
                    return Ok(());
                };
                *entries += 1;
                if *entries > MAX_OBJECTS {
                    return Err(Problem::TooLarge);
                }
                match kind {
                    1 => drop(pointed.insert(place)),
                    2 => self.packed.entry(number as i32).or_default().push(Packed {
                        pack: ObjectIdentifier::new(place as i32, 0),
                        index: last,
                    }),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Reads the objects that are compressed together.
    fn unpack(&mut self) -> Result<(), Problem> {
        if self.holders.is_empty() {
            return Ok(());
        }
        let ids = self.holders.keys().copied();
        let versions = ids.map(|id| self.objects[&id].len()).max().unwrap_or(0);
        if versions > MAX_VERSIONS {
            return Err(Problem::TooLarge);
        }
        let mut left = MAX_PACKED;
        let mut steps = 0u64;
        for lock in self.locks()? {
            for version in 0..versions {
                in_time(self.end)?;
                let Some(copy) = self.copy(version, &lock) else {
                    return Err(Problem::TooLarge);
                };
                let copy = match Pdf::new(copy) {
                    Ok(copy) => copy,
                    // It needs a password.
                    Err(LoadPdfError::Decryption(_)) => continue,
                    Err(LoadPdfError::Invalid) => return Err(Problem::Circle),
                };
                for id in self.holders.keys() {
                    if self.objects[id].len() <= version {
                        continue;
                    }
                    in_time(self.end)?;
                    let Some(stream) = copy.xref().get::<Stream>(*id) else {
                        continue;
                    };
                    let size = unpacked_size(&stream, MAX_PACKED)?;
                    let Ok(data) = stream.decoded() else {
                        continue;
                    };
                    left = left.checked_sub(data.len()).ok_or(Problem::TooLarge)?;
                    debug_assert!(data.len() <= size);
                    if is_deep(&data) {
                        return Err(Problem::TooLarge);
                    }
                    let objects = list(&stream, &data);
                    let count = objects.len() as u64;
                    steps = steps.saturating_add(count.saturating_mul(count));
                    if steps > MAX_STEPS {
                        return Err(Problem::TooLarge);
                    }
                    self.packs.entry(*id).or_default().push(Pack {
                        id: *id,
                        data: data.into_owned(),
                        objects,
                    });
                }
            }
        }
        // As the library does without any table.
        let listed: Vec<(i32, Packed)> = self
            .packs
            .values()
            .flatten()
            .flat_map(|pack| {
                let objects = pack.objects.iter().enumerate();
                objects.map(|(index, (number, _))| {
                    (
                        *number,
                        Packed {
                            pack: pack.id,
                            index,
                        },
                    )
                })
            })
            .collect();
        for (number, packed) in listed {
            self.packed.entry(number).or_default().push(packed);
        }
        Ok(())
    }

    /// Ways to decrypt the file, as entries of its main dictionary. The first one
    /// is for a file that is not encrypted.
    fn locks(&self) -> Result<Vec<Vec<u8>>, Problem> {
        let mut locks = vec![Vec::new()];
        if !has_name(self.data, b"Encrypt") {
            return Ok(locks);
        }
        for (at, start) in self.data.windows(2).enumerate() {
            if start != b"<<" {
                continue;
            }
            in_time(self.end)?;
            let Some(dict) = Dict::from_bytes(&self.data[at..]) else {
                continue;
            };
            let mut lock = b"/Encrypt ".to_vec();
            match dict.get_raw::<Object>("Encrypt") {
                Some(MaybeRef::Ref(to)) => {
                    // Several ones would each give another content.
                    self.check_single(to)?;
                    push_ref(&mut lock, to);
                }
                Some(MaybeRef::NotRef(Object::Dict(dict))) => {
                    lock.extend(dict.data());
                }
                _ => continue,
            }
            match dict.get_raw::<Object>("ID") {
                Some(MaybeRef::Ref(to)) => {
                    self.check_single(to)?;
                    lock.extend(b" /ID ");
                    push_ref(&mut lock, to);
                }
                Some(MaybeRef::NotRef(Object::Array(ids))) => {
                    lock.extend(b" /ID [");
                    lock.extend(ids.data());
                    lock.extend(b"\n]");
                }
                _ => {}
            }
            if !locks.contains(&lock) {
                locks.push(lock);
            }
            if locks.len() > 1 + MAX_VERSIONS {
                return Err(Problem::TooLarge);
            }
        }
        Ok(locks)
    }

    /// Checks an object that says how to read others: it is alone, and it is not in
    /// one of them.
    fn check_single(&self, to: ObjRef) -> Result<(), Problem> {
        if self
            .objects
            .get(&to.into())
            .is_some_and(|all| all.len() > 1)
        {
            return Err(Problem::TooLarge);
        }
        if self.packed.contains_key(&to.obj_number) {
            return Err(Problem::Circle);
        }
        Ok(())
    }

    /// The same file with another end: a table of the objects found, and a single
    /// empty page. The library can then read objects without the list of pages.
    fn copy(&self, version: usize, lock: &[u8]) -> Option<Vec<u8>> {
        let mut free = (1..i32::MAX).rev().filter(|number| {
            let id = ObjectIdentifier::new(*number, 0);
            !self.objects.contains_key(&id)
        });
        let [root, group, page] = [free.next()?, free.next()?, free.next()?];
        let mut copy = Vec::with_capacity(self.data.len() + 60 * self.objects.len() + 1000);
        copy.extend(self.data);
        copy.push(b'\n');
        let mut table = b"xref\n".to_vec();
        for (number, content) in [
            (root, format!("<< /Type /Catalog /Pages {group} 0 R >>")),
            (group, format!("<< /Type /Pages /Kids [{page} 0 R] >>")),
            (page, "<< /Type /Page >>".to_string()),
        ] {
            write!(table, "{number} 1\n{:010} 00000 n \n", copy.len()).ok()?;
            write!(copy, "{number} 0 obj\n{content}\nendobj\n").ok()?;
        }
        for (id, starts) in &self.objects {
            let (at, _) = starts.get(version).or(starts.last())?;
            let (number, generation) = (id.obj_number, id.gen_number);
            if number < 0 || !(0..=99_999).contains(&generation) {
                continue;
            }
            write!(table, "{number} 1\n{at:010} {generation:05} n \n").ok()?;
        }
        let start = copy.len();
        copy.extend(table);
        write!(copy, "trailer\n<< /Root {root} 0 R ").ok()?;
        copy.extend(lock);
        write!(copy, " >>\nstartxref\n{start}\n%%EOF").ok()?;
        Some(copy)
    }

    /// Refuses the objects that are needed to read themselves.
    fn check_circles(&self) -> Result<(), Problem> {
        for id in self.holders.keys() {
            if self.packed.contains_key(&id.obj_number) {
                return Err(Problem::Circle);
            }
            for (_, start) in &self.objects[id] {
                let Some(dict) = Dict::from_bytes(&self.data[*start..]) else {
                    continue;
                };
                for (_, value) in dict.entries() {
                    match value {
                        MaybeRef::Ref(to) => self.check_single(to)?,
                        MaybeRef::NotRef(Object::Array(values)) => {
                            let links = values.raw_iter().filter_map(|value| value.as_obj_ref());
                            for to in links {
                                self.check_single(to)?;
                            }
                        }
                        MaybeRef::NotRef(_) => {}
                    }
                }
            }
        }
        for packed in self.packed.values().flatten() {
            if self.packed.contains_key(&packed.pack.obj_number) {
                return Err(Problem::Circle);
            }
        }
        Ok(())
    }

    /// Counts the pages of all the groups: the library reads them all at once.
    fn count_pages(&mut self) -> Result<(), Problem> {
        let packed = self.packed.keys();
        let packed = packed.map(|number| ObjectIdentifier::new(*number, 0));
        let ids: Vec<_> = self.objects.keys().copied().chain(packed).collect();
        for id in ids {
            self.group(id, 0)?;
        }
        Ok(())
    }

    /// All that an object can be.
    fn versions(&self, id: ObjectIdentifier) -> Vec<Object<'_>> {
        let starts = self.objects.get(&id).into_iter().flatten();
        let alone = starts.map(|(_, start)| &self.data[*start..]);
        let packed = self
            .packed
            .get(&id.obj_number)
            .filter(|_| id.gen_number == 0);
        let packed = packed.into_iter().flatten().flat_map(|packed| {
            let packs = self.packs.get(&packed.pack).into_iter().flatten();
            packs.filter_map(|pack| {
                let (_, start) = pack.objects.get(packed.index)?;
                pack.data.get(*start..).map(skip_spaces)
            })
        });
        let mut places: Vec<&[u8]> = alone.chain(packed).collect();
        places.sort_by_key(|place| (place.as_ptr(), place.len()));
        places.dedup_by_key(|place| (place.as_ptr(), place.len()));
        places.into_iter().filter_map(Object::from_bytes).collect()
    }

    /// The largest group that an object can be.
    fn group(&mut self, id: ObjectIdentifier, depth: u32) -> Result<Group, Problem> {
        match self.groups.get(&id) {
            Some(Some(known)) => return Ok(*known),
            Some(None) => return Err(Problem::Circle),
            None if depth > MAX_GROUPS => return Err(Problem::TooLarge),
            None => self.groups.insert(id, None),
        };
        in_time(self.end)?;
        let mut largest = Group::default();
        let lists: Vec<Vec<Kid>> = {
            let versions = self.versions(id);
            let dicts = versions.iter().filter_map(|object| match object {
                Object::Dict(dict) => Some(dict),
                Object::Stream(stream) => Some(stream.dict()),
                _ => None,
            });
            dicts.flat_map(|dict| self.kids(dict)).collect()
        };
        for list in lists {
            let group = self.sum(&list, depth)?;
            largest.pages = largest.pages.max(group.pages);
            largest.height = largest.height.max(group.height);
        }
        self.groups.insert(id, Some(largest));
        Ok(largest)
    }

    fn sum(&mut self, kids: &[Kid], depth: u32) -> Result<Group, Problem> {
        let mut sum = Group {
            pages: 0,
            height: 1,
        };
        for kid in kids {
            let group = match kid {
                Kid::Page => Group::default(),
                Kid::Group(id) => self.group(*id, depth + 1)?,
                Kid::Inside(kids) => self.sum(kids, depth + 1)?,
            };
            // An empty group takes time too.
            sum.pages = sum.pages.saturating_add(group.pages.max(1));
            sum.height = sum.height.max(group.height + 1);
        }
        if sum.pages > MAX_PAGES || sum.height > MAX_GROUPS {
            return Err(Problem::TooLarge);
        }
        Ok(sum)
    }

    /// What a group can hold: a list for each version of its entry.
    fn kids(&self, dict: &Dict) -> Vec<Vec<Kid>> {
        let list = |array: &Array| -> Vec<Kid> {
            let kids = array.raw_iter().map(|kid| match kid {
                MaybeRef::Ref(to) if self.is_group(to.into()) => Kid::Group(to.into()),
                MaybeRef::NotRef(Object::Dict(dict)) if is_group(&dict) => {
                    Kid::Inside(self.kids(&dict).into_iter().flatten().collect())
                }
                _ => Kid::Page,
            });
            kids.collect()
        };
        match dict.get_raw::<Object>("Kids") {
            Some(MaybeRef::NotRef(Object::Array(kids))) => vec![list(&kids)],
            Some(MaybeRef::Ref(to)) => {
                let versions = self.versions(to.into());
                let arrays = versions.iter().filter_map(|object| match object {
                    Object::Array(kids) => Some(list(kids)),
                    _ => None,
                });
                arrays.collect()
            }
            _ => Vec::new(),
        }
    }

    fn is_group(&self, id: ObjectIdentifier) -> bool {
        let versions = self.versions(id);
        versions.iter().any(|object| match object {
            Object::Dict(dict) => is_group(dict),
            _ => false,
        })
    }
}

/// What a group of pages holds.
enum Kid {
    Page,
    Group(ObjectIdentifier),
    /// Group that is written there.
    Inside(Vec<Kid>),
}

/// Whether the library can take a dictionary for a group of pages. Its type can be
/// in another object.
fn is_group(dict: &Dict) -> bool {
    dict.contains_key("Kids")
        && match dict.get_raw::<Object>("Type") {
            Some(MaybeRef::NotRef(Object::Name(name))) => name.as_ref() as &[u8] == b"Pages",
            Some(MaybeRef::Ref(_)) => true,
            _ => false,
        }
}

/// Number of an object that starts at `at`, and where its content is.
fn id_at(data: &[u8], at: usize) -> Option<(ObjectIdentifier, usize)> {
    // Most numbers are something else: this is only faster.
    let number = |data: &[u8]| data.iter().take_while(|byte| is_number(**byte)).count();
    let mut rest = &data[at..];
    for _ in 0..2 {
        rest = &rest[number(rest)..];
        rest = &rest[rest.iter().take_while(|byte| is_space(**byte)).count()..];
        if rest.first() == Some(&b'%') {
            break;
        }
        if !matches!(rest.first(), Some(byte) if is_number(*byte) || *byte == b'o') {
            return None;
        }
    }
    let id = ObjectIdentifier::from_bytes(&data[at..])?;
    // A comment before can hold the same word.
    let mut end = at;
    let end = loop {
        end += data[end..].windows(3).position(|word| word == b"obj")? + 3;
        if ObjectIdentifier::from_bytes(&data[at..end]).is_some() {
            break end;
        }
    };
    let rest = skip_spaces(&data[end..]);
    Some((id, data.len() - rest.len()))
}

fn is_number(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.')
}

fn is_space(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

/// Skips the spaces and the comments.
fn skip_spaces(mut data: &[u8]) -> &[u8] {
    loop {
        data = &data[data.iter().take_while(|byte| is_space(**byte)).count()..];
        if data.first() != Some(&b'%') {
            return data;
        }
        let is_end = |byte: &u8| matches!(byte, b'\n' | b'\r');
        data = &data[data.iter().position(is_end).unwrap_or(data.len())..];
    }
}

/// Number written with these bytes. One that is too large is out of the file.
fn value(bytes: &[u8]) -> usize {
    bytes.iter().fold(0usize, |value, byte| {
        value.saturating_mul(256).saturating_add(usize::from(*byte))
    })
}

/// Whether a name is somewhere in a file. Its letters can be written as numbers.
fn has_name(data: &[u8], name: &[u8]) -> bool {
    let is_there = |(at, _): (usize, &u8)| {
        let mut rest = &data[at + 1..];
        for letter in name {
            let next = match rest {
                [b'#', digits @ ..] => {
                    let code = digits
                        .get(..2)
                        .and_then(|code| std::str::from_utf8(code).ok());
                    let code = code.and_then(|code| u8::from_str_radix(code, 16).ok());
                    rest = digits.get(2..).unwrap_or_default();
                    code
                }
                [next, after @ ..] => {
                    rest = after;
                    Some(*next)
                }
                [] => None,
            };
            if next != Some(*letter) {
                return false;
            }
        }
        true
    };
    data.iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
        .any(is_there)
}

fn push_ref(out: &mut Vec<u8>, to: ObjRef) {
    out.extend(format!("{} {} R", to.obj_number, to.gen_number).bytes());
}

/// Number and place of the objects that a stream holds.
fn list(stream: &Stream, data: &[u8]) -> Vec<(i32, usize)> {
    let number = |name: &str| stream.dict().get::<usize>(name);
    let (Some(count), Some(first)) = (number("N"), number("First")) else {
        return Vec::new();
    };
    let mut rest = data;
    let mut next = || {
        rest = skip_spaces(rest);
        let value = match Object::from_bytes(rest) {
            Some(Object::Number(value)) => value.as_i64(),
            _ => return None,
        };
        rest = &rest[rest.iter().take_while(|byte| is_number(**byte)).count()..];
        Some(value)
    };
    let mut objects = Vec::new();
    for _ in 0..count {
        let (Some(number), Some(place)) = (next(), next()) else {
            break;
        };
        let place = usize::try_from(place).unwrap_or(usize::MAX);
        objects.push((number as i32, first.saturating_add(place)));
    }
    objects
}
