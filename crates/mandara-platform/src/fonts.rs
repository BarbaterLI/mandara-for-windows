//! Font installation contracts (the port plan's P2.4 fonts service).
//!
//! Linux has fontconfig: a font file in the user's font directory is
//! found on the next cache refresh. Windows installs a font per user by
//! placing the file under the user's font directory and recording it in
//! the current user's `Fonts` registry key (which needs no administrator),
//! then loading it for the session. The contract names what both hosts
//! do: install for this user, and take it back out.

use crate::Result;

/// A font this user installed through the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledFont {
    /// The font's full name (the name table's, or the file's stem where
    /// the file records none), as the platform's font list shows it.
    pub full_name: String,
    /// The file the host keeps the font in, within its font directory.
    pub file_name: String,
}

/// Installing fonts for the user, without an administrator.
pub trait FontHost {
    /// Installs `font` (an OpenType or TrueType file) for the current
    /// user under `file_name`, and makes it available to running
    /// applications where the platform allows it.
    fn install_for_user(&self, font: &[u8], file_name: &str) -> Result<InstalledFont>;

    /// Removes a font [`install_for_user`](Self::install_for_user) put in.
    fn uninstall_for_user(&self, font: &InstalledFont) -> Result<()>;
}

/// Bytes of the sfnt header before the table directory.
const SFNT_HEADER_BYTES: usize = 12;
/// Bytes of one table directory record: tag, checksum, offset, length.
const SFNT_RECORD_BYTES: usize = 16;
/// Bytes of the name table's own head: format, count, string offset.
const NAME_HEAD_BYTES: usize = 6;
/// Bytes of one name record.
const NAME_RECORD_BYTES: usize = 12;
/// Name ID 4: the full name ("Mandara Sans Bold").
const NAME_FULL: u16 = 4;
/// The Macintosh (QuickDraw) and Windows platform ids.
const PLATFORM_MACINTOSH: u16 = 1;
const PLATFORM_WINDOWS: u16 = 3;
/// The Windows encodings whose strings are UTF-16 (UCS-2, and UCS-4 for
/// the plane every name lives on).
const ENCODINGS_UTF16: [u16; 2] = [1, 10];
/// The Macintosh Roman encoding.
const ENCODING_MAC_ROMAN: u16 = 0;
/// The English language ids of both platforms: Macintosh English, and
/// Windows English (United States).
const LANGUAGE_MAC_ENGLISH: u16 = 0;
const LANGUAGE_WINDOWS_ENGLISH: u16 = 0x0409;

/// One name record with its string.
struct Entry<'a> {
    platform: u16,
    encoding: u16,
    language: u16,
    name_id: u16,
    text: &'a [u8],
}

/// The full name an OpenType or TrueType file records in its name table
/// (name ID 4, the Windows record in English when there is one, else any
/// Windows record, else the Macintosh one). `None` for a file without a
/// readable name table. The function is pure, so it is tested on every
/// platform.
pub fn font_full_name(font: &[u8]) -> Option<String> {
    let u16_at = |bytes: &[u8], offset: usize| -> Option<u16> {
        Some(u16::from_be_bytes(
            bytes.get(offset..offset + 2)?.try_into().ok()?,
        ))
    };
    let tables = u16_at(font, 4)? as usize;
    let name_table = (0..tables).find_map(|table| {
        let record = SFNT_HEADER_BYTES + table * SFNT_RECORD_BYTES;
        if font.get(record..record + 4)? != b"name" {
            return None;
        }
        let at = u32::from_be_bytes(font.get(record + 8..record + 12)?.try_into().ok()?) as usize;
        font.get(at..)
    })?;
    let entries = entries(name_table)?;
    pick(
        &entries,
        PLATFORM_WINDOWS,
        LANGUAGE_WINDOWS_ENGLISH,
        |encoding| ENCODINGS_UTF16.contains(&encoding),
        decode_utf16,
    )
    .or_else(|| {
        pick(
            &entries,
            PLATFORM_MACINTOSH,
            LANGUAGE_MAC_ENGLISH,
            |encoding| encoding == ENCODING_MAC_ROMAN,
            decode_mac_roman,
        )
    })
}

/// The name table's records, as far as the bytes go.
fn entries(name: &[u8]) -> Option<Vec<Entry<'_>>> {
    let u16_at = |offset: usize| -> Option<u16> {
        Some(u16::from_be_bytes(
            name.get(offset..offset + 2)?.try_into().ok()?,
        ))
    };
    let records = u16_at(2)? as usize;
    let strings_at = u16_at(4)? as usize;
    (0..records)
        .map(|record| {
            let at = NAME_HEAD_BYTES + record * NAME_RECORD_BYTES;
            let text_at = strings_at + u16_at(at + 10)? as usize;
            Some(Entry {
                platform: u16_at(at)?,
                encoding: u16_at(at + 2)?,
                language: u16_at(at + 4)?,
                name_id: u16_at(at + 6)?,
                text: name.get(text_at..text_at + u16_at(at + 8)? as usize)?,
            })
        })
        .collect()
}

/// The full-name string of the records of `platform` whose encoding
/// passes `encoding_ok`: the English one when there is one, else the
/// first. Decoded by `decode`.
fn pick(
    entries: &[Entry<'_>],
    platform: u16,
    english: u16,
    encoding_ok: impl Fn(u16) -> bool,
    decode: fn(&[u8]) -> Option<String>,
) -> Option<String> {
    let of_platform = |entry: &Entry<'_>| {
        entry.name_id == NAME_FULL && entry.platform == platform && encoding_ok(entry.encoding)
    };
    let chosen = entries
        .iter()
        .find(|entry| of_platform(entry) && entry.language == english)
        .or_else(|| entries.iter().find(|entry| of_platform(entry)))?;
    decode(chosen.text)
}

/// A Windows record's string: UTF-16, big-endian.
fn decode_utf16(text: &[u8]) -> Option<String> {
    if text.is_empty() || text.len() % 2 != 0 {
        return None;
    }
    let words = text
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes(*pair))
        .collect::<Vec<u16>>();
    Some(String::from_utf16_lossy(&words))
}

/// A Macintosh record's string: Macintosh Roman, read as Latin (the bytes
/// every font name shares).
fn decode_mac_roman(text: &[u8]) -> Option<String> {
    (!text.is_empty()).then(|| text.iter().copied().map(char::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font file holding one `name` table, as the parser reads it.
    fn font(entries: &[(u16, u16, u16, &str)]) -> Vec<u8> {
        // A Windows record's string is UTF-16; a Macintosh one is single bytes.
        let encoded = |platform: &u16, text: &str| {
            if *platform == PLATFORM_MACINTOSH {
                text.as_bytes().to_vec()
            } else {
                text.encode_utf16().flat_map(u16::to_be_bytes).collect()
            }
        };
        let strings: Vec<u8> = entries
            .iter()
            .flat_map(|(platform, _, _, text)| encoded(platform, text))
            .collect();
        let mut file = Vec::new();
        file.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // TrueType's version
        file.extend_from_slice(&1u16.to_be_bytes()); // one table
        file.extend_from_slice(&[0; 6]); // search range and its kin
        let table_at = SFNT_HEADER_BYTES + SFNT_RECORD_BYTES;
        file.extend_from_slice(b"name");
        file.extend_from_slice(&[0; 4]); // checksum
        file.extend_from_slice(&(table_at as u32).to_be_bytes());
        let table_len = NAME_HEAD_BYTES + NAME_RECORD_BYTES * entries.len() + strings.len();
        file.extend_from_slice(&(table_len as u32).to_be_bytes());
        file.extend_from_slice(&[0, 0]); // format
        file.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        let strings_at = NAME_HEAD_BYTES + NAME_RECORD_BYTES * entries.len();
        file.extend_from_slice(&(strings_at as u16).to_be_bytes());
        let mut offset = 0usize;
        for (platform, encoding, language, text) in entries {
            file.extend_from_slice(&platform.to_be_bytes());
            file.extend_from_slice(&encoding.to_be_bytes());
            file.extend_from_slice(&language.to_be_bytes());
            file.extend_from_slice(&NAME_FULL.to_be_bytes());
            let bytes = encoded(platform, text).len();
            file.extend_from_slice(&(bytes as u16).to_be_bytes());
            file.extend_from_slice(&(offset as u16).to_be_bytes());
            offset += bytes;
        }
        file.extend_from_slice(&strings);
        file
    }

    /// The records: (platform, encoding, language, text).
    const WINDOWS: u16 = PLATFORM_WINDOWS;
    const UCS_2: u16 = 1;
    const MAC: u16 = PLATFORM_MACINTOSH;
    const ROMAN: u16 = ENCODING_MAC_ROMAN;
    const FRENCH: u16 = 0x040C;

    #[test]
    fn the_windows_record_names_the_font() {
        let file = font(&[(
            WINDOWS,
            UCS_2,
            LANGUAGE_WINDOWS_ENGLISH,
            "Mandara Sans Bold",
        )]);
        assert_eq!(font_full_name(&file).as_deref(), Some("Mandara Sans Bold"));
    }

    #[test]
    fn english_wins_over_another_language() {
        let file = font(&[
            (WINDOWS, UCS_2, FRENCH, "Mandara gras"),
            (
                WINDOWS,
                UCS_2,
                LANGUAGE_WINDOWS_ENGLISH,
                "Mandara Sans Bold",
            ),
        ]);
        assert_eq!(font_full_name(&file).as_deref(), Some("Mandara Sans Bold"));
    }

    #[test]
    fn any_windows_record_beats_the_macintosh_one() {
        let file = font(&[
            (MAC, ROMAN, LANGUAGE_MAC_ENGLISH, "Mandara Sans Bold Roman"),
            (WINDOWS, UCS_2, FRENCH, "Mandara gras"),
        ]);
        assert_eq!(font_full_name(&file).as_deref(), Some("Mandara gras"));
    }

    #[test]
    fn the_macintosh_record_is_read_when_it_is_all_there_is() {
        let file = font(&[(MAC, ROMAN, LANGUAGE_MAC_ENGLISH, "Mandara Sans Bold")]);
        assert_eq!(font_full_name(&file).as_deref(), Some("Mandara Sans Bold"));
    }

    #[test]
    fn other_name_ids_are_not_the_full_name() {
        // The family name (ID 1) is not the full name.
        let mut file = font(&[(WINDOWS, UCS_2, LANGUAGE_WINDOWS_ENGLISH, "Mandara Sans")]);
        let record = SFNT_HEADER_BYTES + SFNT_RECORD_BYTES + NAME_HEAD_BYTES;
        file[record + 6..record + 8].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(font_full_name(&file), None);
    }

    #[test]
    fn a_file_without_a_name_table_has_no_full_name() {
        assert_eq!(font_full_name(&[0; 64]), None);
        let mut other = font(&[(
            WINDOWS,
            UCS_2,
            LANGUAGE_WINDOWS_ENGLISH,
            "Mandara Sans Bold",
        )]);
        other[SFNT_HEADER_BYTES..SFNT_HEADER_BYTES + 4].copy_from_slice(b"cmap");
        assert_eq!(font_full_name(&other), None);
        // Truncated in the middle of the directory.
        let file = font(&[(
            WINDOWS,
            UCS_2,
            LANGUAGE_WINDOWS_ENGLISH,
            "Mandara Sans Bold",
        )]);
        assert_eq!(font_full_name(&file[..file.len() / 2]), None);
    }
}
