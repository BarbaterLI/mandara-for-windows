//! Default COSMIC shortcuts are overridden in the user's custom map.

use super::{Binding, Encoding};
use anyhow::{Result, ensure};
use mandara_i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity(u8, u32);

/// The keysym a COSMIC key names: libxkbcommon's table on Linux and FreeBSD;
/// on Windows X11's `keysymdef.h` for the printable ASCII range and the
/// editing, navigation, function and modifier keys.
pub(crate) fn keysym(name: &str) -> u32 {
    #[cfg(windows)]
    {
        named_keysym(name).unwrap_or_else(|| {
            name.strip_prefix('F').or_else(|| name.strip_prefix('f'))
                .and_then(|digits| digits.parse::<u32>().ok())
                .filter(|number| (1..=FUNCTION_KEYS).contains(number))
                .map(|number| F1 + number - 1)
                .unwrap_or(0)
        })
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
    use xkbcommon::xkb;
    let exact = xkb::keysym_from_name(name, xkb::KEYSYM_NO_FLAGS).raw();
    if exact == 0 {
        xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE).raw()
    } else {
        exact
    }
    }
}

/// The keysyms of X11's `keysymdef.h` Windows resolves by name: a single
/// printable ASCII character is its code point (X11 defines Latin-1 so),
/// then the punctuation, keypad, editing, navigation, modifier and
/// function-key names below as written, then without regard to case, as
/// libxkbcommon is asked twice on the other platforms.
#[cfg(windows)]
fn named_keysym(name: &str) -> Option<u32> {
    const NAMED: &[(&str, u32)] = &[
        ("BackSpace", 0xff08),
        ("Tab", 0xff09),
        ("Return", 0xff0d),
        ("Escape", 0xff1b),
        ("space", 0x20),
        ("exclam", 0x21),
        ("quotedbl", 0x22),
        ("numbersign", 0x23),
        ("dollar", 0x24),
        ("percent", 0x25),
        ("ampersand", 0x26),
        ("apostrophe", 0x27),
        ("quoteright", 0x27),
        ("parenleft", 0x28),
        ("parenright", 0x29),
        ("asterisk", 0x2a),
        ("plus", 0x2b),
        ("comma", 0x2c),
        ("minus", 0x2d),
        ("period", 0x2e),
        ("slash", 0x2f),
        ("colon", 0x3a),
        ("semicolon", 0x3b),
        ("less", 0x3c),
        ("equal", 0x3d),
        ("greater", 0x3e),
        ("question", 0x3f),
        ("at", 0x40),
        ("bracketleft", 0x5b),
        ("backslash", 0x5c),
        ("bracketright", 0x5d),
        ("asciicircum", 0x5e),
        ("underscore", 0x5f),
        ("grave", 0x60),
        ("quoteleft", 0x60),
        ("braceleft", 0x7b),
        ("bar", 0x7c),
        ("braceright", 0x7d),
        ("asciitilde", 0x7e),
        ("KP_0", 0xffb0),
        ("KP_1", 0xffb1),
        ("KP_2", 0xffb2),
        ("KP_3", 0xffb3),
        ("KP_4", 0xffb4),
        ("KP_5", 0xffb5),
        ("KP_6", 0xffb6),
        ("KP_7", 0xffb7),
        ("KP_8", 0xffb8),
        ("KP_9", 0xffb9),
        ("Delete", 0xffff),
        ("Insert", 0xff63),
        ("Home", 0xff50),
        ("End", 0xff57),
        ("Page_Up", 0xff55),
        ("Page_Down", 0xff56),
        ("Left", 0xff51),
        ("Up", 0xff52),
        ("Right", 0xff53),
        ("Down", 0xff54),
        ("Print", 0xff61),
        ("Pause", 0xff13),
        ("Menu", 0xff67),
        ("KP_Enter", 0xff8d),
        ("KP_Add", 0xffab),
        ("KP_Subtract", 0xffad),
        ("KP_Multiply", 0xffaa),
        ("KP_Divide", 0xffaf),
        ("KP_Decimal", 0xffae),
        ("Shift_L", 0xffe1),
        ("Shift_R", 0xffe2),
        ("Control_L", 0xffe3),
        ("Control_R", 0xffe4),
        ("Caps_Lock", 0xffe5),
        ("Alt_L", 0xffe9),
        ("Alt_R", 0xffea),
        ("Super_L", 0xffeb),
        ("Super_R", 0xffec),
        ("Hyper_L", 0xffed),
        ("Hyper_R", 0xffee),
        ("Num_Lock", 0xff7f),
    ];
    let [character] = *name.as_bytes() else {
        return NAMED
            .iter()
            .find(|(known, _)| *known == name)
            .or_else(|| NAMED.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)))
            .map(|(_, keysym)| *keysym);
    };
    (character.is_ascii_graphic()).then_some(u32::from(character))
}

/// X11's `XK_F1`; the keysyms run on from it through `XK_F35`.
#[cfg(windows)]
const F1: u32 = 0xffbe;
/// How many of the numbered function keys have a two-digit name Windows
/// resolves (`F1` to `F12`, the keyboard's own row).
#[cfg(windows)]
const FUNCTION_KEYS: u32 = 12;

/// COSMIC compares modifiers and keysym; descriptions and keycodes do not
/// participate in Binding's native equality implementation.
pub fn identity(row: &Binding) -> Result<Identity> {
    let modifiers = row
        .fields
        .iter()
        .find(|field| field.label == "Modifiers")
        .ok_or_else(|| anyhow::anyhow!("missing COSMIC modifiers"))?;
    let names: Vec<super::formats::cosmic::Modifier> = ron::from_str(&modifiers.value)?;
    let mut mask = 0;
    for name in names {
        mask |= name.mask();
    }
    let key = row
        .fields
        .iter()
        .find(|field| field.label == "Key")
        .map(|field| ron::from_str::<String>(&field.value))
        .transpose()?;
    let symbol = key.as_deref().map_or(0, keysym);
    Ok(Identity(mask, symbol))
}

fn entry(row: &Binding, disabled: bool) -> Result<String> {
    let mut result = String::from("(");
    for (index, field) in row
        .fields
        .iter()
        .filter(|field| field.label != "Action")
        .enumerate()
    {
        if index != 0 {
            result.push_str(", ");
        }
        result.push_str(match field.label {
            "Modifiers" => "modifiers",
            "Key" => "key",
            "Keycode" => "keycode",
            "Description" => "description",
            _ => anyhow::bail!("unknown COSMIC field"),
        });
        result.push_str(": ");
        result.push_str(&Encoding::RonValue.encode(&field.value)?);
    }
    result.push_str("): ");
    if disabled {
        result.push_str("Disable");
    } else {
        let action = row
            .fields
            .iter()
            .find(|field| field.label == "Action")
            .ok_or_else(|| anyhow::anyhow!("missing COSMIC action"))?;
        result.push_str(&Encoding::RonValue.encode(&action.value)?);
    }
    Ok(result)
}

/// Append only overrides. A moved default gets Disable at its original chord;
/// installed defaults keep receiving package updates.
pub fn override_default(custom: &str, before: &Binding, after: &Binding) -> Result<String> {
    let rows = super::parse(
        crate::compositor::Target::Cosmic,
        std::path::Path::new("custom"),
        custom,
    )?;
    let old = identity(before)?;
    let new = identity(after)?;
    for row in &rows {
        let key = identity(row)?;
        ensure!(
            key != old && key != new,
            "{}",
            t("A custom shortcut already uses this key. Edit that shortcut instead.")
        );
    }
    // Find the map's closing brace through RON's borrowed top-level span, so
    // trailing comments and whitespace remain byte-for-byte intact.
    let close = map_end(custom)?;
    let mut added = String::new();
    if let Some(last) = rows.last().and_then(|row| row.fields.last()) {
        let tail = ron::Deserializer::from_str(&custom[last.range.end..close])?;
        if !tail.remainder().starts_with(',') {
            added.push(',');
        }
    }
    added.push('\n');
    if old != new {
        added.push_str("    ");
        added.push_str(&entry(before, true)?);
        added.push_str(",\n");
    }
    added.push_str("    ");
    added.push_str(&entry(after, false)?);
    added.push_str(",\n");
    let mut result = String::with_capacity(custom.len() + added.len());
    result.push_str(&custom[..close]);
    result.push_str(&added);
    result.push_str(&custom[close..]);
    super::parse(
        crate::compositor::Target::Cosmic,
        std::path::Path::new("custom"),
        &result,
    )?;
    Ok(result)
}

fn map_end(source: &str) -> Result<usize> {
    use serde::Deserialize as _;
    let mut parser = ron::Deserializer::from_str(source)?;
    serde::de::IgnoredAny::deserialize(&mut parser)?;
    let close = source
        .len()
        .checked_sub(parser.remainder().len() + 1)
        .ok_or_else(|| anyhow::anyhow!("invalid COSMIC map span"))?;
    ensure!(
        source.as_bytes().get(close) == Some(&b'}'),
        "invalid COSMIC map span"
    );
    Ok(close)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compositor::Target;

    /// Windows' own table agrees with X11's names for the keys a binding names.
    #[cfg(windows)]
    #[test]
    fn windows_names_the_ascii_range_and_the_common_keys() {
        assert_eq!(keysym("q"), 0x71);
        assert_eq!(keysym("plus"), 0x2b);
        assert_eq!(keysym("Return"), 0xff0d);
        assert_eq!(keysym("RETURN"), 0xff0d);
        assert_eq!(keysym("F5"), 0xffc2);
        assert_eq!(keysym("Super_L"), 0xffeb);
        assert_eq!(keysym(""), 0);
        assert_eq!(keysym("adiaeresis"), 0, "outside the table");
    }

    #[test]
    fn native_key_resolution_preserves_exact_case_and_retries_unknown_spellings() {
        assert_eq!(keysym("return"), keysym("Return"));
        assert_ne!(keysym("a"), keysym("A"));
        assert_eq!(keysym("not-a-keysym"), 0);
        let parse = |key| {
            super::super::parse(
                Target::Cosmic,
                std::path::Path::new("custom"),
                &format!("{{(modifiers:[Super],key:\"{key}\"): Close}}"),
            )
        };
        assert_eq!(
            identity(&parse("return").unwrap()[0]).unwrap(),
            identity(&parse("Return").unwrap()[0]).unwrap()
        );
        assert!(parse("not-a-keysym").is_err());
    }

    #[test]
    fn default_overrides_preserve_trailing_comments_and_separators() {
        let row = super::super::parse(
            Target::Cosmic,
            std::path::Path::new("defaults"),
            "{(modifiers:[Super],key:\"q\"): Close}",
        )
        .unwrap()
        .remove(0);
        for tail in [
            ", // keep\n",
            ", /* keep */",
            " /* before */ , // after\n",
            " // keep\n",
            " /* keep */",
        ] {
            let custom = format!("{{(modifiers:[Alt],key:\"F12\"): Close{tail}}}");
            let next = override_default(&custom, &row, &row).unwrap();
            assert!(next.starts_with(&custom[..custom.len() - 1]));
            assert_eq!(
                super::super::parse(Target::Cosmic, std::path::Path::new("custom"), &next)
                    .unwrap()
                    .len(),
                2
            );
        }
    }

    #[test]
    fn moved_defaults_are_disabled_and_overridden_without_copying_the_catalog() {
        let defaults = "{(modifiers: [Super], key: \"q\"): Close}";
        let before =
            super::super::parse(Target::Cosmic, std::path::Path::new("defaults"), defaults)
                .unwrap()
                .remove(0);
        let mut after = before.clone();
        after.fields[1].value = "\"w\"".into();
        let custom = "// keep\n{(modifiers:[Alt],key:\"F12\"): Spawn(\"foot\")} // trailing }\n";
        let next = override_default(custom, &before, &after).unwrap();
        assert!(next.starts_with("// keep\n{(modifiers:[Alt],key:\"F12\"): Spawn(\"foot\"),"));
        assert!(next.ends_with("} // trailing }\n"));
        let rows =
            super::super::parse(Target::Cosmic, std::path::Path::new("custom"), &next).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].fields.last().unwrap().value, "Disable");
        assert_eq!(rows[2].chord.as_deref(), Some("super+w"));
        assert!(override_default(&next, &before, &after).is_err());
        let same = override_default("{}", &before, &before).unwrap();
        assert_eq!(
            super::super::parse(Target::Cosmic, std::path::Path::new("custom"), &same)
                .unwrap()
                .len(),
            1
        );
    }
}
