//! Importing a Linux install's configuration into this one (the port
//! plan's P1.6).
//!
//! A config file moves between machines as text; what does not move is
//! the paths inside it: a wallpaper under `~/Pictures/Wallpapers` or a
//! script under `/home/...` names a folder this machine does not have.
//! The import copies the file (never over an existing config — the rule
//! that existing settings stay as the user left them) and walks the
//! parsed TOML for string values that are Linux-shaped paths, reporting
//! every one to re-point.
//!
//! Values starting `~` are rewritten to this machine's home: a `~`-rooted
//! wallpaper folder is as valid here as there. Everything else —
//! absolute `/…` paths, `/home/…`, `/usr/…` — is reported untouched, and
//! the import lands beside any existing config rather than replacing it.

use std::path::{Path, PathBuf};

use anyhow::Context;

/// What an import found and where it landed.
#[derive(Debug, Default, PartialEq)]
pub struct ImportReport {
    /// Where the imported file now lives. `None` when the source could not
    /// be read or parsed as TOML.
    pub imported_as: Option<PathBuf>,
    /// Config paths whose values name Linux-only locations the user must
    /// re-point (`wallpaper.dir = "/home/sara/…"`), in document order.
    pub linux_paths: Vec<Finding>,
}

/// One config value naming a location the machine does not have.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// The value's dotted path in the TOML document (`bar.margin` …).
    pub key: String,
    /// The value as written.
    pub value: String,
}

/// The file name an import lands under when a config already exists.
const BESIDE_NAME: &str = "config-linux-import.toml";
/// The file name an import lands under when no config exists yet.
const PRIMARY_NAME: &str = "config.toml";

/// Imports `source` into `config_dir`, returning what it found.
///
/// `~`-rooted values are rewritten through `expand_tilde` for this
/// machine; `/`-rooted values are reported; an existing `config.toml`
/// is never touched — the import lands beside it.
pub fn import_from_linux(source: &Path, config_dir: &Path) -> anyhow::Result<ImportReport> {
    let text =
        std::fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let mut parsed: toml::Value =
        toml::from_str(&text).with_context(|| format!("parsing {} as TOML", source.display()))?;
    let mut report = ImportReport {
        imported_as: None,
        linux_paths: Vec::new(),
    };
    // A parsed TOML document is always a table at its root.
    walk_table(
        parsed.as_table_mut().expect("a TOML document is a table"),
        &mut String::new(),
        &mut report.linux_paths,
    );

    std::fs::create_dir_all(config_dir)
        .with_context(|| format!("creating {}", config_dir.display()))?;
    let primary = config_dir.join(PRIMARY_NAME);
    let target = if primary.exists() {
        config_dir.join(BESIDE_NAME)
    } else {
        primary
    };
    let serialized = toml::to_string_pretty(&parsed).context("serializing the imported config")?;
    std::fs::write(&target, serialized).with_context(|| format!("writing {}", target.display()))?;
    report.imported_as = Some(target);
    Ok(report)
}

/// Walks a table's values: strings get path treatment, tables recurse.
fn walk_table(
    table: &mut toml::map::Map<String, toml::Value>,
    prefix: &mut String,
    findings: &mut Vec<Finding>,
) {
    for (key, value) in table.iter_mut() {
        let base = prefix.len();
        if !prefix.is_empty() {
            prefix.push('.');
        }
        prefix.push_str(key);
        match value {
            toml::Value::String(text) => {
                // The original is taken before the write so the match's
                // borrow of the slot ends before it is assigned.
                let original = text.clone();
                if let Some(rewritten) = linux_path(&original) {
                    *value = toml::Value::String(rewritten);
                    findings.push(Finding {
                        key: prefix.clone(),
                        value: original,
                    });
                }
            }
            toml::Value::Table(inner) => walk_table(inner, prefix, findings),
            toml::Value::Array(items) => walk_array(items, prefix, findings),
            _ => {}
        }
        prefix.truncate(base);
    }
}

fn walk_array(items: &mut [toml::Value], prefix: &mut String, findings: &mut Vec<Finding>) {
    for (index, item) in items.iter_mut().enumerate() {
        let base = prefix.len();
        prefix.push('[');
        prefix.push_str(&index.to_string());
        prefix.push(']');
        match item {
            toml::Value::String(text) => {
                let original = text.clone();
                if let Some(rewritten) = linux_path(&original) {
                    *item = toml::Value::String(rewritten);
                    findings.push(Finding {
                        key: prefix.clone(),
                        value: original,
                    });
                }
            }
            toml::Value::Table(inner) => walk_table(inner, prefix, findings),
            toml::Value::Array(inner) => walk_array(inner, prefix, findings),
            _ => {}
        }
        prefix.truncate(base);
    }
}

/// What a Linux-shaped string value becomes: `~`-rooted ones re-root at
/// this machine's home (rewritten), absolute ones are reported as-is
/// (rewritten to themselves — the user re-points them), everything else
/// stays.
fn linux_path(text: &str) -> Option<String> {
    if text.starts_with("~/") || text == "~" {
        let expanded = crate::paths::expand_tilde(text);
        Some(expanded.to_string_lossy().into_owned())
    } else if text.starts_with('/') {
        Some(text.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> PathBuf {
        tempfile::tempdir().expect("a temp dir").keep()
    }

    #[test]
    fn tilde_values_re_root_and_absolute_paths_are_reported() {
        let dir = tempdir();
        let source = dir.join("source.toml");
        std::fs::write(
            &source,
            "[wallpaper]\ndir = \"~/Pictures/Wallpapers\"\nlabel = \"clouds\"\n\n[media]\nscript = \"/home/sara/bin/notify\"\n",
        )
        .unwrap();
        let config_dir = dir.join("config");
        let report = import_from_linux(&source, &config_dir).unwrap();
        assert_eq!(report.imported_as, Some(config_dir.join("config.toml")));
        assert_eq!(
            report.linux_paths,
            vec![
                Finding {
                    key: "media.script".into(),
                    value: "/home/sara/bin/notify".into()
                },
                Finding {
                    key: "wallpaper.dir".into(),
                    value: "~/Pictures/Wallpapers".into()
                },
            ]
        );
        // Read back as a document: a Windows path is escaped in the file's text.
        let imported: toml::Value =
            toml::from_str(&std::fs::read_to_string(config_dir.join("config.toml")).unwrap())
                .unwrap();
        let imported = |section: &str, key: &str| {
            imported
                .get(section)
                .and_then(|table| table.get(key))
                .and_then(toml::Value::as_str)
        };
        // The tilde value was rewritten for this machine, not copied as text
        // (read back: a Windows path is escaped in the file's text).
        let expanded = crate::paths::home().join("Pictures").join("Wallpapers");
        // Compared as paths: the tilde's expansion keeps its own separators.
        assert_eq!(
            imported("wallpaper", "dir").map(Path::new),
            Some(expanded.as_path())
        );
        assert_eq!(imported("media", "script"), Some("/home/sara/bin/notify"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_config_is_never_replaced() {
        let dir = tempdir();
        let source = dir.join("source.toml");
        std::fs::write(&source, "[wallpaper]\ndir = \"~/Pictures/Wallpapers\"\n").unwrap();
        let config_dir = dir.join("config");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.toml"), "# mine\n").unwrap();
        let report = import_from_linux(&source, &config_dir).unwrap();
        assert_eq!(
            report.imported_as,
            Some(config_dir.join("config-linux-import.toml"))
        );
        assert_eq!(
            std::fs::read_to_string(config_dir.join("config.toml")).unwrap(),
            "# mine\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_strings_and_windows_paths_are_not_findings() {
        let mut table = toml::map::Map::new();
        table.insert("label".into(), toml::Value::String("clouds".into()));
        table.insert(
            "path".into(),
            toml::Value::String("C:\\Users\\sara\\Pictures".into()),
        );
        table.insert("count".into(), toml::Value::Integer(4));
        let mut findings = Vec::new();
        walk_table(&mut table, &mut String::new(), &mut findings);
        assert!(findings.is_empty());
    }
}
