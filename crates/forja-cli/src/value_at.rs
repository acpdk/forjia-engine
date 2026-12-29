//! One value out of something that serde can write, without writing the rest.

use std::fmt::Display;

use serde::Serialize;
use serde::ser::{self, Serializer};
use serde_json::{Error, Map, Value};

type Found = Result<Option<Value>, Error>;

/// The value at the end of `place`, names with dots between them, as a JSON file would have it.
/// It is what looking for `place` in the whole JSON finds, but only what is asked for is written:
/// a promise looks at one number of an entity in every tick.
pub(crate) fn value_at<T: Serialize + ?Sized>(value: &T, place: &str) -> Found {
    find(value, Some(place))
}

fn find<T: Serialize + ?Sized>(value: &T, place: Option<&str>) -> Found {
    match place {
        Some(place) => value.serialize(Finder { place }),
        None => written(value).map(Some),
    }
}

/// As a file would have it: a number of 32 bits is the one that was written, 0.1 and not
/// 0.10000000149, and one that is not a number is null.
fn written<T: Serialize + ?Sized>(value: &T) -> Result<Value, Error> {
    serde_json::from_str(&serde_json::to_string(value)?)
}

/// Goes into the first name of `place`.
struct Finder<'p> {
    place: &'p str,
}

impl<'p> Finder<'p> {
    fn split(&self) -> (&'p str, Option<&'p str>) {
        self.place.split_once('.').map_or((self.place, None), |(name, rest)| (name, Some(rest)))
    }

    fn inside(&self) -> Inside<'p> {
        let (name, rest) = self.split();
        Inside { name, rest, index: name.parse().ok(), next: 0, is_here: false, found: None }
    }
}

/// A list, a map or a struct in which one value is looked for.
struct Inside<'p> {
    name: &'p str,
    rest: Option<&'p str>,
    index: Option<usize>,
    next: usize,
    /// Whether the last key of a map was the name.
    is_here: bool,
    found: Option<Value>,
}

/// The fields of a variant of an enum, which JSON writes as `{"variant": ...}`. Games have few, so all are kept.
struct InVariant<'p> {
    place: &'p str,
    variant: &'static str,
    written: Value,
}

impl InVariant<'_> {
    fn find(self) -> Found {
        value_at(
            &Value::Object([(self.variant.to_string(), self.written)].into_iter().collect()),
            self.place,
        )
    }
}

impl Inside<'_> {
    fn offer<T: Serialize + ?Sized>(&mut self, is_it: bool, value: &T) -> Result<(), Error> {
        if is_it {
            self.found = find(value, self.rest)?;
        }
        Ok(())
    }

    fn next_item<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let is_it = self.index == Some(self.next);
        self.next = self.next.saturating_add(1);
        self.offer(is_it, value)
    }
}

/// Numbers, texts and flags have nothing inside.
macro_rules! nothing_inside {
    ($($name:ident: $type:ty),*) => {
        $(fn $name(self, _: $type) -> Found {
            Ok(None)
        })*
    };
}

impl<'p> Serializer for Finder<'p> {
    type Ok = Option<Value>;
    type Error = Error;
    type SerializeSeq = Inside<'p>;
    type SerializeTuple = Inside<'p>;
    type SerializeTupleStruct = Inside<'p>;
    type SerializeTupleVariant = InVariant<'p>;
    type SerializeMap = Inside<'p>;
    type SerializeStruct = Inside<'p>;
    type SerializeStructVariant = InVariant<'p>;

    nothing_inside! {
        serialize_bool: bool, serialize_char: char, serialize_str: &str,
        serialize_i8: i8, serialize_i16: i16, serialize_i32: i32, serialize_i64: i64, serialize_i128: i128,
        serialize_u8: u8, serialize_u16: u16, serialize_u32: u32, serialize_u64: u64, serialize_u128: u128,
        serialize_f32: f32, serialize_f64: f64, serialize_unit_struct: &'static str
    }

    fn collect_str<T: Display + ?Sized>(self, _: &T) -> Found {
        Ok(None)
    }

    fn serialize_none(self) -> Found {
        Ok(None)
    }

    fn serialize_unit(self) -> Found {
        Ok(None)
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Found {
        Ok(None)
    }

    /// JSON writes them as a list of numbers.
    fn serialize_bytes(self, bytes: &[u8]) -> Found {
        bytes.serialize(self)
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Found {
        value.serialize(self)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, value: &T) -> Found {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Found {
        let (name, rest) = self.split();
        if name == variant { find(value, rest) } else { Ok(None) }
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Inside<'p>, Error> {
        Ok(self.inside())
    }

    fn serialize_tuple(self, _: usize) -> Result<Inside<'p>, Error> {
        Ok(self.inside())
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Inside<'p>, Error> {
        Ok(self.inside())
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Inside<'p>, Error> {
        Ok(self.inside())
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Inside<'p>, Error> {
        Ok(self.inside())
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<InVariant<'p>, Error> {
        Ok(InVariant { place: self.place, variant, written: Value::Array(Vec::new()) })
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<InVariant<'p>, Error> {
        Ok(InVariant { place: self.place, variant, written: Value::Object(Map::new()) })
    }
}

macro_rules! items {
    ($($trait:ident $method:ident),*) => {
        $(impl ser::$trait for Inside<'_> {
            type Ok = Option<Value>;
            type Error = Error;

            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
                self.next_item(value)
            }

            fn end(self) -> Found {
                Ok(self.found)
            }
        })*
    };
}

items!(SerializeSeq serialize_element, SerializeTuple serialize_element,
    SerializeTupleStruct serialize_field);

macro_rules! fields {
    ($($trait:ident),*) => {
        $(impl ser::$trait for Inside<'_> {
            type Ok = Option<Value>;
            type Error = Error;

            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                name: &'static str,
                value: &T,
            ) -> Result<(), Error> {
                self.offer(name == self.name, value)
            }

            fn end(self) -> Found {
                Ok(self.found)
            }
        })*
    };
}

fields!(SerializeStruct);

impl ser::SerializeTupleVariant for InVariant<'_> {
    type Ok = Option<Value>;
    type Error = Error;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        if let Value::Array(items) = &mut self.written {
            items.push(written(value)?);
        }
        Ok(())
    }

    fn end(self) -> Found {
        self.find()
    }
}

impl ser::SerializeStructVariant for InVariant<'_> {
    type Ok = Option<Value>;
    type Error = Error;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        if let Value::Object(items) = &mut self.written {
            items.insert(name.into(), written(value)?);
        }
        Ok(())
    }

    fn end(self) -> Found {
        self.find()
    }
}

impl ser::SerializeMap for Inside<'_> {
    type Ok = Option<Value>;
    type Error = Error;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        // JSON has its own way to write each kind of key: 3 is "3".
        let Value::Object(written) = serde_json::to_value(OneKey(key))? else { return Ok(()) };
        self.is_here = written.contains_key(self.name);
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.offer(self.is_here, value)
    }

    fn end(self) -> Found {
        Ok(self.found)
    }
}

/// A map with only this key.
struct OneKey<'k, T: ?Sized>(&'k T);

impl<T: Serialize + ?Sized> Serialize for OneKey<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([(self.0, ())])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;

    #[derive(Serialize)]
    enum Kind {
        Unit,
        One(Pair),
        Two(u8, f32),
        Named { name: String, pair: Pair },
    }

    #[derive(Serialize)]
    struct Pair(f32, Option<i64>);

    #[derive(Serialize)]
    struct Whole(Vec<Pair>);

    #[derive(Serialize)]
    struct Flat {
        inner: u8,
        list: Vec<u8>,
    }

    #[derive(Serialize)]
    struct Everything {
        kinds: Vec<Kind>,
        numbers: BTreeMap<u32, f32>,
        flags: BTreeMap<bool, char>,
        whole: Whole,
        nothing: Option<Flat>,
        something: Option<Flat>,
        unit: (),
        #[serde(rename = "with.dot")]
        with_dot: u8,
        #[serde(flatten)]
        flat: Flat,
        #[serde(skip_serializing_if = "Option::is_none")]
        skipped: Option<u8>,
        limits: [f32; 3],
        far: f64,
        text: &'static str,
    }

    fn everything() -> Everything {
        let pair = |x| Pair(x, Some(-3));
        Everything {
            kinds: vec![
                Kind::Unit,
                Kind::One(pair(0.1)),
                Kind::Two(7, 0.3),
                Kind::Named { name: "a".into(), pair: Pair(1.0, None) },
            ],
            numbers: [(3, 0.1), (40, f32::NAN)].into(),
            flags: [(true, 'x')].into(),
            whole: Whole(vec![pair(16_777_216.0), pair(-0.0)]),
            nothing: None,
            something: Some(Flat { inner: 1, list: vec![4, 5] }),
            unit: (),
            with_dot: 1,
            flat: Flat { inner: 2, list: vec![6] },
            skipped: None,
            limits: [f32::INFINITY, f32::MIN_POSITIVE, 0.1],
            far: 0.1,
            text: "0",
        }
    }

    /// Every place of a JSON value, and some that it does not have.
    fn places(value: &Value, place: &str, found: &mut Vec<String>) {
        let mut inside = |name: &str, value: &Value| {
            let place = if place.is_empty() { name.into() } else { format!("{place}.{name}") };
            places(value, &place, found);
        };
        match value {
            Value::Array(items) => {
                items.iter().enumerate().for_each(|(at, it)| inside(&at.to_string(), it));
                inside("+0", &Value::Null);
                inside("99", &Value::Null);
            }
            Value::Object(items) => items.iter().for_each(|(name, it)| inside(name, it)),
            _ => {}
        }
        if !place.is_empty() {
            found.push(place.to_string());
        }
        found.extend(["0", "no", "Unit", "One"].map(|name| format!("{place}.{name}")));
    }

    /// What `place` finds in the whole JSON.
    fn in_json<'v>(value: &'v Value, place: &str) -> Option<&'v Value> {
        place.split('.').try_fold(value, |value, name| match value {
            Value::Array(items) => items.get(name.parse::<usize>().ok()?),
            _ => value.get(name),
        })
    }

    #[test]
    fn finds_what_the_whole_json_has_in_every_place() {
        let everything = everything();
        let whole = written(&everything).unwrap();
        let mut all = Vec::new();
        places(&whole, "", &mut all);
        assert!(all.len() > 100, "{}", all.len());
        for place in all {
            let found = value_at(&everything, &place).unwrap();
            assert_eq!(found.as_ref(), in_json(&whole, &place), "{place}");
        }
        assert_eq!(value_at(&everything, "kinds.3.Named.pair.0").unwrap(), Some(json!(1.0)));
        assert_eq!(value_at(&everything, "numbers.3").unwrap(), Some(json!(0.1)));
        assert_eq!(value_at(&everything, "numbers.40").unwrap(), Some(Value::Null));
    }
}
