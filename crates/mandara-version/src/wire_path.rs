//! Paths in companion requests and answers, kept byte for byte. JSON text
//! is UTF-8, so serde's own `PathBuf` encoding refuses a path that isn't
//! (a picture named on another system, a home folder in a legacy
//! encoding), and the request would fail before the companion starts.
//! Here a UTF-8 path stays a plain string, exactly as before, and any other
//! is written as the array of its bytes and read back unchanged (its UTF-16
//! units on Windows, where those are what a path is made of).
//!
//! `#[serde(with = "mandara_version::wire_path")]` on a `PathBuf` field,
//! `#[serde(default, with = "mandara_version::wire_path::option")]` on an
//! `Option<PathBuf>`.

use std::ffi::OsString;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserializer, Serializer};

pub fn serialize<S: Serializer>(path: &impl AsRef<Path>, s: S) -> Result<S::Ok, S::Error> {
    let path = path.as_ref();
    match path.to_str() {
        Some(text) => s.serialize_str(text),
        // Linux and FreeBSD: the bytes a path is made of.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        None => s.collect_seq(path.as_os_str().as_bytes()),
        #[cfg(windows)]
        None => s.collect_seq(path.as_os_str().encode_wide()),
    }
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
    d.deserialize_any(PathVisitor)
}

struct PathVisitor;

impl<'de> Visitor<'de> for PathVisitor {
    type Value = PathBuf;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a path: a string, or the array of its bytes")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<PathBuf, E> {
        Ok(PathBuf::from(v))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<PathBuf, E> {
        Ok(PathBuf::from(v))
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<PathBuf, E> {
        self.visit_byte_buf(v.to_vec())
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<PathBuf, E> {
        Ok(from_units(v))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<PathBuf, A::Error> {
        // The hint is the sender's word: reserved only up to a path's size.
        let mut units = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(PATH_MAX));
        while let Some(unit) = seq.next_element::<Unit>()? {
            units.push(unit);
        }
        Ok(from_units(units))
    }
}

/// What a path that is not UTF-8 is made of: its bytes on Linux and
/// FreeBSD, its UTF-16 units on Windows.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
type Unit = u8;
#[cfg(windows)]
type Unit = u16;

/// A path from its units ([`Unit`]).
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn from_units(units: Vec<Unit>) -> PathBuf {
    PathBuf::from(OsString::from_vec(units))
}

/// As above, from UTF-16 units.
#[cfg(windows)]
fn from_units(units: Vec<Unit>) -> PathBuf {
    PathBuf::from(OsString::from_wide(&units))
}

/// Longest path reserved for up front (Linux's `PATH_MAX`).
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const PATH_MAX: usize = 4096;

/// As above on Windows: the longest path the system accepts, in units.
#[cfg(windows)]
const PATH_MAX: usize = 32_767;

/// The same for an `Option<PathBuf>` (`null` when absent).
pub mod option {
    use super::*;

    pub fn serialize<S: Serializer>(path: &Option<PathBuf>, s: S) -> Result<S::Ok, S::Error> {
        match path {
            Some(p) => super::serialize(p, s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PathBuf>, D::Error> {
        d.deserialize_option(OptionVisitor)
    }

    struct OptionVisitor;

    impl<'de> Visitor<'de> for OptionVisitor {
        type Value = Option<PathBuf>;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a path or nothing")
        }

        fn visit_none<E: de::Error>(self) -> Result<Option<PathBuf>, E> {
            Ok(None)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Option<PathBuf>, E> {
            Ok(None)
        }

        fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Option<PathBuf>, D::Error> {
            super::deserialize(d).map(Some)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Paths {
        #[serde(with = "super")]
        one: PathBuf,
        #[serde(default, with = "super::option")]
        maybe: Option<PathBuf>,
    }

    /// A path that is not UTF-8: bytes outside UTF-8 on Linux and FreeBSD,
    /// a lone surrogate on Windows.
    fn odd() -> PathBuf {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            use std::os::unix::ffi::OsStringExt as _;
            PathBuf::from(OsString::from_vec(b"/home/u/Bilder/logo\xff\xfe.png".to_vec()))
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt as _;
            let mut units: Vec<u16> = r"C:\Users\u\Bilder\logo".encode_utf16().collect();
            units.push(0xD800);
            units.extend(".png".encode_utf16());
            PathBuf::from(OsString::from_wide(&units))
        }
    }

    #[test]
    fn utf8_paths_stay_strings_and_others_survive_byte_for_byte() {
        let plain = Paths { one: "/home/u/a b.png".into(), maybe: Some("/tmp/é".into()) };
        let json = serde_json::to_string(&plain).unwrap();
        assert_eq!(json, r#"{"one":"/home/u/a b.png","maybe":"/tmp/é"}"#, "the same text serde wrote before");
        assert_eq!(serde_json::from_str::<Paths>(&json).unwrap(), plain);
        let both = Paths { one: odd(), maybe: Some(odd()) };
        let json = serde_json::to_string(&both).unwrap();
        assert_eq!(serde_json::from_str::<Paths>(&json).unwrap(), both);
        let none = Paths { one: odd(), maybe: None };
        let json = serde_json::to_string(&none).unwrap();
        assert_eq!(serde_json::from_str::<Paths>(&json).unwrap(), none);
        assert_eq!(serde_json::from_str::<Paths>(r#"{"one":"/x"}"#).unwrap(), Paths { one: "/x".into(), maybe: None });
        // A unit out of range is refused, not wrapped (a byte here, a
        // UTF-16 unit on Windows).
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let out_of_range = r#"{"one":[47,300]}"#;
        #[cfg(windows)]
        let out_of_range = r#"{"one":[47,70000]}"#;
        assert!(serde_json::from_str::<Paths>(out_of_range).is_err());
        // The text side (recipes, configuration) keeps working too.
        let toml = toml::to_string(&plain).unwrap();
        assert_eq!(toml::from_str::<Paths>(&toml).unwrap(), plain);
    }
}
