//! The two path rules an archive's entries must pass, kept apart from the
//! installer that reads archives: they are pure `Path` arithmetic, so the
//! plugin runtime applies them on every platform — a plugin's entry point
//! is checked with [`safe_relative`] wherever Mandara builds — while
//! unpacking AppImages and packages stays with the Linux desktop.
//!
//! On Windows the rules hold as written, and a little more: a drive
//! prefix or a rooted path is a `Prefix` / `RootDir` component there, which
//! is neither normal nor the current directory.

use std::path::{Component, Path};

/// Whether `rel` is a relative path that stays inside the folder it is
/// resolved from: nothing but ordinary components and `.`.
pub fn safe_relative(rel: &Path) -> bool {
    !rel.as_os_str().is_empty()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Whether a symlink at `at` (relative to the root) pointing to `target`
/// stays inside the root.
pub fn link_stays_inside(at: &Path, target: &Path) -> bool {
    if target.is_absolute() {
        return false;
    }
    let mut depth: i64 = at
        .parent()
        .map(|p| {
            p.components()
                .filter(|c| matches!(c, Component::Normal(_)))
                .count() as i64
        })
        .unwrap_or(0);
    for c in target.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ordinary_relative_paths_pass() {
        assert!(safe_relative(Path::new("plugin.wasm")));
        assert!(safe_relative(Path::new("icons/a.png")));
        assert!(safe_relative(Path::new("./plugin.wasm")));
        assert!(!safe_relative(Path::new("")));
        assert!(!safe_relative(Path::new("../plugin.wasm")));
        assert!(!safe_relative(Path::new("a/../..")));
        assert!(!safe_relative(Path::new("/etc/passwd")));
    }

    /// Windows reads `C:` and `\` as components of their own; both fail
    /// the rule there, where on Unix they would be ordinary names.
    #[cfg(windows)]
    #[test]
    fn windows_roots_and_drives_do_not_pass() {
        assert!(!safe_relative(Path::new(r"C:\plugin.wasm")));
        assert!(!safe_relative(Path::new(r"\plugin.wasm")));
        assert!(!safe_relative(Path::new(r"C:plugin.wasm")));
    }

    #[test]
    fn link_rules() {
        assert!(link_stays_inside(Path::new("a/b"), Path::new("c")));
        assert!(link_stays_inside(Path::new("a/b"), Path::new("../c")));
        assert!(!link_stays_inside(Path::new("a/b"), Path::new("../../c")));
        assert!(!link_stays_inside(Path::new("a"), Path::new("/etc/passwd")));
    }
}
