//! Compact JSON of a serializable value with object keys sorted and every `id` key
//! left out, written in one pass. It produces the bytes of serializing a
//! `serde_json::Value` (whose maps are sorted) after removing those keys, without
//! building that tree, which cost most of a score fingerprint.
//!
//! Not part of the public API: it is shared with the other Acorde crates.

use serde::ser::{self, Serialize};
use std::borrow::Cow;

#[derive(Debug)]
pub(crate) struct Error;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("value has no JSON form")
    }
}

impl std::error::Error for Error {}

impl ser::Error for Error {
    fn custom<T: std::fmt::Display>(_: T) -> Self {
        Error
    }
}

/// The canonical bytes of `value`, or those of `null` when it has no JSON form.
pub fn to_canonical_vec<T: Serialize + ?Sized>(value: &T) -> Vec<u8> {
    to_vec_without(value, &["id"], None)
}

/// Like [`to_canonical_vec`], leaving out every key in `skip`, and `skip_root` from the
/// outermost object only.
pub(crate) fn to_vec_without<T: Serialize + ?Sized>(
    value: &T,
    skip: &'static [&'static str],
    skip_root: Option<&'static str>,
) -> Vec<u8> {
    let mut writer = Writer {
        skip,
        skip_root,
        ..Writer::default()
    };
    match value.serialize(&mut writer) {
        Ok(()) => writer.out,
        Err(Error) => b"null".to_vec(),
    }
}

/// The text `serde_json::to_string_pretty` writes for `serde_json::to_value(value)` (keys
/// sorted, `id` kept), without building that tree. `None` when the value has no JSON form.
pub fn to_sorted_pretty<T: Serialize + ?Sized>(value: &T) -> Option<String> {
    let mut writer = Writer::default();
    value.serialize(&mut writer).ok()?;
    String::from_utf8(indent(&writer.out)).ok()
}

/// Lay out compact JSON the way `serde_json`'s pretty formatter does.
fn indent(compact: &[u8]) -> Vec<u8> {
    fn newline(out: &mut Vec<u8>, depth: usize) {
        out.push(b'\n');
        out.resize(out.len() + depth * 2, b' ');
    }
    let mut out = Vec::with_capacity(compact.len() * 2);
    let (mut depth, mut index) = (0, 0);
    while index < compact.len() {
        let byte = compact[index];
        match byte {
            b'"' => {
                let mut end = index + 1;
                while compact[end] != b'"' {
                    end += if compact[end] == b'\\' { 2 } else { 1 };
                }
                out.extend_from_slice(&compact[index..=end]);
                index = end;
            }
            b'{' | b'[' => {
                out.push(byte);
                if matches!(compact.get(index + 1), Some(b'}' | b']')) {
                    out.push(compact[index + 1]);
                    index += 1;
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            b'}' | b']' => {
                depth -= 1;
                newline(&mut out, depth);
                out.push(byte);
            }
            b',' => {
                out.push(byte);
                newline(&mut out, depth);
            }
            b':' => out.extend_from_slice(b": "),
            _ => out.push(byte),
        }
        index += 1;
    }
    out
}

#[derive(Default)]
struct Writer {
    out: Vec<u8>,
    /// Scratch for putting an object's entries into key order.
    reorder: Vec<u8>,
    /// The entries of every open object, innermost last: each key and where its `"key":value`
    /// bytes lie in the output.
    entries: Vec<(Cow<'static, str>, usize, usize)>,
    skip: &'static [&'static str],
    skip_root: Option<&'static str>,
}

impl Writer {
    fn scalar<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        serde_json::to_writer(&mut self.out, value).map_err(|_| Error)
    }

    fn seq(&mut self, close: &'static str) -> Seq<'_> {
        self.out.push(b'[');
        Seq {
            writer: self,
            first: true,
            close,
        }
    }

    fn object(&mut self, close: &'static str) -> Object<'_> {
        self.out.push(b'{');
        let start = self.out.len();
        let first = self.entries.len();
        Object {
            writer: self,
            first,
            start,
            key: None,
            close,
        }
    }

    fn key(&mut self, key: &str) -> Result<(), Error> {
        // Field names need no escaping; writing them directly skips the scan and copy.
        if key.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\') {
            self.out.push(b'"');
            self.out.extend_from_slice(key.as_bytes());
            self.out.push(b'"');
            Ok(())
        } else {
            self.scalar(key)
        }
    }

    /// Open `{"variant":`, the wrapper of an enum variant with data.
    fn variant(&mut self, variant: &'static str) -> Result<(), Error> {
        self.out.push(b'{');
        self.scalar(variant)?;
        self.out.push(b':');
        Ok(())
    }
}

struct Seq<'a> {
    writer: &'a mut Writer,
    first: bool,
    close: &'static str,
}

impl Seq<'_> {
    fn element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        if !std::mem::take(&mut self.first) {
            self.writer.out.push(b',');
        }
        value.serialize(&mut *self.writer)
    }

    fn finish(self) -> Result<(), Error> {
        self.writer.out.extend_from_slice(self.close.as_bytes());
        Ok(())
    }
}

struct Object<'a> {
    writer: &'a mut Writer,
    /// This object's first entry in [`Writer::entries`].
    first: usize,
    start: usize,
    /// A map key waiting for its value.
    key: Option<String>,
    close: &'static str,
}

impl Object<'_> {
    fn entry<T: Serialize + ?Sized>(
        &mut self,
        key: Cow<'static, str>,
        value: &T,
    ) -> Result<(), Error> {
        let comma = self.writer.out.len();
        if self.writer.entries.len() > self.first {
            self.writer.out.push(b',');
        }
        let begin = self.writer.out.len();
        self.writer.key(key.as_ref())?;
        self.writer.out.push(b':');
        value.serialize(&mut *self.writer)?;
        // A dropped entry is still serialized, so that a value without a JSON form
        // fails the whole value.
        // The outermost object's entries begin right after the opening brace.
        let root = self.start == 1 && self.writer.skip_root == Some(key.as_ref());
        if root || self.writer.skip.contains(&key.as_ref()) {
            self.writer.out.truncate(comma);
        } else {
            let end = self.writer.out.len();
            self.writer.entries.push((key, begin, end));
        }
        Ok(())
    }

    fn finish(self) -> Result<(), Error> {
        let Writer {
            out,
            reorder,
            entries,
            ..
        } = &mut *self.writer;
        let own = &mut entries[self.first..];
        if !own.windows(2).all(|pair| pair[0].0 < pair[1].0) {
            // Stable, so that of a repeated key the last value wins, as in a map.
            own.sort_by(|a, b| a.0.cmp(&b.0));
            reorder.clear();
            for (index, (key, begin, end)) in own.iter().enumerate() {
                if own.get(index + 1).is_some_and(|next| next.0 == *key) {
                    continue;
                }
                if !reorder.is_empty() {
                    reorder.push(b',');
                }
                reorder.extend_from_slice(&out[*begin..*end]);
            }
            out.truncate(self.start);
            out.extend_from_slice(reorder);
        }
        entries.truncate(self.first);
        out.extend_from_slice(self.close.as_bytes());
        Ok(())
    }
}

macro_rules! scalars {
    ($($method:ident: $type:ty),*) => {
        $(fn $method(self, value: $type) -> Result<(), Error> {
            self.scalar(&value)
        })*
    };
}

impl<'a> ser::Serializer for &'a mut Writer {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Seq<'a>;
    type SerializeTuple = Seq<'a>;
    type SerializeTupleStruct = Seq<'a>;
    type SerializeTupleVariant = Seq<'a>;
    type SerializeMap = Object<'a>;
    type SerializeStruct = Object<'a>;
    type SerializeStructVariant = Object<'a>;

    scalars!(serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32,
        serialize_i64: i64, serialize_u8: u8, serialize_u16: u16, serialize_u32: u32,
        serialize_u64: u64, serialize_f64: f64, serialize_char: char, serialize_str: &str,
        serialize_bytes: &[u8]);

    // A JSON value holds no integer wider than 64 bits.
    fn serialize_i128(self, value: i128) -> Result<(), Error> {
        self.scalar(&i64::try_from(value).map_err(|_| Error)?)
    }

    fn serialize_u128(self, value: u128) -> Result<(), Error> {
        self.scalar(&u64::try_from(value).map_err(|_| Error)?)
    }

    // A JSON value holds `f32` widened to `f64`, which prints more digits.
    fn serialize_f32(self, value: f32) -> Result<(), Error> {
        self.scalar(&f64::from(value))
    }

    fn serialize_none(self) -> Result<(), Error> {
        self.serialize_unit()
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Error> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Error> {
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Error> {
        self.serialize_unit()
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), Error> {
        self.scalar(variant)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        if self.skip.contains(&variant) {
            self.out.extend_from_slice(b"{}");
            return Ok(());
        }
        self.variant(variant)?;
        value.serialize(&mut *self)?;
        self.out.push(b'}');
        Ok(())
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Seq<'a>, Error> {
        Ok(self.seq("]"))
    }

    fn serialize_tuple(self, _: usize) -> Result<Seq<'a>, Error> {
        Ok(self.seq("]"))
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Seq<'a>, Error> {
        Ok(self.seq("]"))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Seq<'a>, Error> {
        self.variant(variant)?;
        Ok(self.seq("]}"))
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Object<'a>, Error> {
        Ok(self.object("}"))
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Object<'a>, Error> {
        Ok(self.object("}"))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Object<'a>, Error> {
        self.variant(variant)?;
        Ok(self.object("}}"))
    }
}

macro_rules! sequence {
    ($trait:ident, $method:ident) => {
        impl ser::$trait for Seq<'_> {
            type Ok = ();
            type Error = Error;

            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
                self.element(value)
            }

            fn end(self) -> Result<(), Error> {
                self.finish()
            }
        }
    };
}

sequence!(SerializeSeq, serialize_element);
sequence!(SerializeTuple, serialize_element);
sequence!(SerializeTupleStruct, serialize_field);
sequence!(SerializeTupleVariant, serialize_field);

impl ser::SerializeMap for Object<'_> {
    type Ok = ();
    type Error = Error;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        self.key = Some(match serde_json::to_value(key) {
            Ok(serde_json::Value::String(key)) => key,
            Ok(serde_json::Value::Number(key)) => key.to_string(),
            Ok(serde_json::Value::Bool(key)) => key.to_string(),
            _ => return Err(Error),
        });
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let key = self.key.take().ok_or(Error)?;
        self.entry(Cow::Owned(key), value)
    }

    fn end(self) -> Result<(), Error> {
        self.finish()
    }
}

macro_rules! fields {
    ($trait:ident) => {
        impl ser::$trait for Object<'_> {
            type Ok = ();
            type Error = Error;

            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                key: &'static str,
                value: &T,
            ) -> Result<(), Error> {
                self.entry(Cow::Borrowed(key), value)
            }

            fn end(self) -> Result<(), Error> {
                self.finish()
            }
        }
    };
}

fields!(SerializeStruct);
fields!(SerializeStructVariant);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};

    fn remove_ids(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(object) => {
                object.remove("id");
                object.values_mut().for_each(remove_ids);
            }
            serde_json::Value::Array(values) => values.iter_mut().for_each(remove_ids),
            _ => {}
        }
    }

    /// The bytes of the tree-building path this serializer replaced.
    fn by_tree<T: Serialize>(value: &T) -> Vec<u8> {
        let mut value = serde_json::to_value(value).unwrap_or_default();
        remove_ids(&mut value);
        serde_json::to_vec(&value).unwrap()
    }

    #[derive(serde::Serialize)]
    enum Shape {
        Unit,
        New(f32),
        Tuple(u8, i64),
        Struct { z: bool, a: char, id: String },
    }

    #[derive(serde::Serialize)]
    struct Nested {
        zeta: Vec<Shape>,
        id: String,
        alpha: Option<f32>,
        #[serde(flatten)]
        extra: BTreeMap<String, f64>,
        numbers: HashMap<u32, &'static str>,
        pair: (u64, f64),
    }

    #[test]
    fn matches_the_tree_building_path() {
        let value = Nested {
            zeta: vec![
                Shape::Unit,
                Shape::New(0.1),
                Shape::Tuple(3, -4),
                Shape::Struct {
                    z: true,
                    a: '"',
                    id: "drop".into(),
                },
            ],
            id: "drop".into(),
            alpha: Some(f32::NAN),
            extra: BTreeMap::from([("beta".into(), 1e300), ("é\n".into(), -0.0)]),
            numbers: HashMap::from([(10, "ten"), (9, "nine")]),
            pair: (u64::MAX, 2.0),
        };
        assert_eq!(to_canonical_vec(&value), by_tree(&value));
    }

    #[test]
    fn pretty_output_matches_the_tree_building_path() {
        let value = serde_json::json!({
            "z": [], "a": {}, "id": "kept \"{[,:\\", "n": [1.5, null, {"id": 2, "b": [true]}],
        });
        assert_eq!(
            to_sorted_pretty(&value).unwrap(),
            serde_json::to_string_pretty(&value).unwrap()
        );
    }

    #[test]
    fn a_value_without_a_json_form_is_null() {
        let value = HashMap::from([((1, 2), 3)]);
        assert_eq!(to_canonical_vec(&value), by_tree(&value));
        assert_eq!(to_canonical_vec(&[u128::MAX]), by_tree(&[u128::MAX]));
    }
}
