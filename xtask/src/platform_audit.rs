//! The Windows port's isolation checks (`cargo xtask platform-audit`).
//!
//! The port's rule is that Windows API *calls* appear only in
//! `mandara-platform-windows` (plan §2.4) and that neither platform
//! inherits the other's code paths implicitly. Two checks enforce the
//! rules and fail the audit; one reports the migration backlog:
//!
//! 1. **Windows API isolation** (fails): no `windows`-crate calls or
//!    dependencies anywhere under `crates/` except
//!    `mandara-platform-windows`. A `cfg(windows)` branch by itself is
//!    not a violation — platform-conditional *behaviour* (paths,
//!    defaults) is fine anywhere; the rule guards the API surface.
//! 2. **Explicit platform gates** (fails): the implicit forms the port
//!    removed must not come back — `cfg(not(target_os = "freebsd"))`
//!    and `cfg(not(target_os = "linux"))` (with their `any(test, …)` /
//!    `all(test, …)` variants) mean "everything else is Linux", which
//!    Windows would inherit by accident.
//! 3. **Linux-only APIs behind gates** (reported; `--strict` fails): a
//!    file that calls Linux-only interfaces (Wayland, D-Bus, `/proc`,
//!    systemd, XDG) without an explicit `target_os = "linux"` gate in
//!    it would compile into a Windows build. The count is the port's
//!    migration backlog, tracked as the stage 1 file list shrinks.

use std::path::{Path, PathBuf};

use crate::loc::files_with_ext;

/// One violation: a file and what it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub file: PathBuf,
    pub reason: String,
}

/// The audit's findings: rule violations (which fail the audit) and the
/// ungated Linux-only backlog (which reports).
#[derive(Default, Debug)]
pub struct Audit {
    pub windows_surface: Vec<Violation>,
    pub implicit_gates: Vec<Violation>,
    pub ungated_linux_apis: Vec<Violation>,
}

/// The one crate Windows calls may live in.
const WINDOWS_CRATE: &str = "mandara-platform-windows";

/// Patterns that mean Windows API *calls* (the `windows` crate's module
/// paths, with the common prefixes spelled out so a partial path still
/// matches).
const WINDOWS_MARKERS: &[&str] = &[
    "windows::Win32",
    "windows::core",
    "windows_core",
    "Win32::Foundation",
    "Win32::System",
    "Win32::UI",
    "Win32::Graphics",
    "Win32::Storage",
    "Win32::Security",
];

/// Dependency names that bring Win32 in, matched as line-leading crate
/// names followed by an equals sign.
const WINDOWS_DEPS: &[&str] = &[
    "windows",
    "windows-sys",
    "windows-core",
    "windows-strings",
    "windows-registry",
];

/// The implicit gates the port replaced with explicit ones.
const IMPLICIT_GATES: &[&str] = &[
    "cfg(not(target_os = \"freebsd\"))",
    "cfg(not(target_os = \"linux\"))",
    "cfg(any(test, not(target_os = \"freebsd\")))",
    "cfg(any(test, not(target_os = \"linux\")))",
    "cfg(all(test, not(target_os = \"freebsd\")))",
    "cfg(all(test, not(target_os = \"linux\")))",
];

/// Linux-only interfaces (a conservative set: the report is a backlog,
/// not a judgment, so a false negative only hides work, and a false
/// positive is listed for a look).
const LINUX_ONLY: &[&str] = &[
    "zbus",
    "wayland_client::",
    "wayland-client",
    "wayland_protocols",
    "wl_shm",
    "zwlr_",
    "zxdg_",
    "ext_session_lock",
    "\"/proc/",
    "\"/sys/",
    "systemd",
    "logind",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
];

/// Whether a file states an explicit Linux gate (`cfg(target_os =
/// "linux")`, plain or inside `any(` / `all(`).
fn has_linux_gate(text: &str) -> bool {
    text.contains("target_os = \"linux\"")
}

/// Runs the audit against `root`'s crates.
pub fn audit_at(root: &Path) -> Audit {
    let mut audit = Audit::default();
    let crates = root.join("crates");
    for file in files_with_ext(&crates, "rs") {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let in_windows_crate = file
            .components()
            .any(|c| c.as_os_str().to_string_lossy() == WINDOWS_CRATE);
        if !in_windows_crate && WINDOWS_MARKERS.iter().any(|m| text.contains(m)) {
            audit.windows_surface.push(Violation {
                file: file.clone(),
                reason: "Windows API calls outside mandara-platform-windows".into(),
            });
        }
        if !in_windows_crate && IMPLICIT_GATES.iter().any(|m| text.contains(m)) {
            audit.implicit_gates.push(Violation {
                file: file.clone(),
                reason: "implicit not(freebsd)/not(linux) platform gate".into(),
            });
        }
        if !in_windows_crate
            && LINUX_ONLY.iter().any(|m| text.contains(m))
            && !has_linux_gate(&text)
        {
            audit.ungated_linux_apis.push(Violation {
                file,
                reason: "Linux-only interface without an explicit linux gate".into(),
            });
        }
    }
    for file in files_with_ext(&crates, "toml") {
        let in_windows_crate = file
            .components()
            .any(|c| c.as_os_str().to_string_lossy() == WINDOWS_CRATE);
        if in_windows_crate {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        // A dependency is a line naming the crate and an equals sign, so a
        // comment mentioning "windows-sys" is not a dependency.
        let declares_windows = text.lines().any(|line| {
            WINDOWS_DEPS.iter().any(|name| {
                let line = line.trim_start();
                line.starts_with(name) && line[name.len()..].trim_start().starts_with('=')
            })
        });
        if declares_windows {
            audit.windows_surface.push(Violation {
                file,
                reason: "windows-crate dependency outside mandara-platform-windows".into(),
            });
        }
    }
    audit
}

/// `cargo xtask platform-audit [--strict]`: prints the audit and fails
/// on rule violations (and, with `--strict`, on the backlog too — the
/// day the migration is done, plain mode and strict mode agree).
pub fn platform_audit(args: &[String]) -> crate::Result<()> {
    let strict = args.iter().any(|a| a == "--strict");
    let audit = audit_at(&crate::root());
    let print = |title: &str, list: &[Violation]| {
        println!("{title}: {}", list.len());
        for v in list.iter().take(PRINTED) {
            println!("  {}: {}", v.file.display(), v.reason);
        }
        if list.len() > PRINTED {
            println!("  … and {} more", list.len() - PRINTED);
        }
    };
    print(
        "Windows API surface outside the platform crate",
        &audit.windows_surface,
    );
    print("implicit platform gates", &audit.implicit_gates);
    print(
        "Linux-only APIs without a gate (migration backlog)",
        &audit.ungated_linux_apis,
    );
    if !audit.windows_surface.is_empty() || !audit.implicit_gates.is_empty() {
        Err("platform isolation rules are violated (see above)".into())
    } else if strict && !audit.ungated_linux_apis.is_empty() {
        Err("strict mode: ungated Linux-only APIs remain (see the backlog above)".into())
    } else {
        Ok(())
    }
}

/// Violations listed before the count takes over.
const PRINTED: usize = 20;

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("mandara-platform-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crates/app/src")).unwrap();
        std::fs::create_dir_all(root.join(format!("crates/{WINDOWS_CRATE}/src"))).unwrap();
        root
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let file = root.join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    #[test]
    fn a_comment_mentioning_a_windows_crate_is_not_a_dependency() {
        let root = tree();
        write(
            &root,
            "crates/app/Cargo.toml",
            "# beside it (windows-sys on Windows)\nskwird-client = \"0.4.0\"\n",
        );
        let audit = audit_at(&root);
        assert!(audit.windows_surface.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_clean_tree_passes() {
        let root = tree();
        write(&root, "crates/app/src/main.rs", "fn main() {}\n");
        write(
            &root,
            "crates/app/Cargo.toml",
            "[dependencies]\nserde = \"1\"\n",
        );
        let audit = audit_at(&root);
        assert!(audit.windows_surface.is_empty());
        assert!(audit.implicit_gates.is_empty());
        assert!(audit.ungated_linux_apis.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn win32_calls_outside_the_platform_crate_are_a_violation() {
        let root = tree();
        write(
            &root,
            "crates/app/src/win.rs",
            "use windows::Win32::Foundation::HWND;\nfn thing() {}\n",
        );
        let audit = audit_at(&root);
        assert_eq!(audit.windows_surface.len(), 1);
        assert!(audit.windows_surface[0].file.ends_with("win.rs"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_windows_cfg_branch_without_api_calls_is_not_a_violation() {
        let root = tree();
        write(
            &root,
            "crates/app/src/layout.rs",
            "#[cfg(target_os = \"windows\")]\nfn windows_default() -> u32 { 4 }\n",
        );
        let audit = audit_at(&root);
        assert!(audit.windows_surface.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_platform_crate_is_the_allowlist() {
        let root = tree();
        write(
            &root,
            &format!("crates/{WINDOWS_CRATE}/src/win.rs"),
            "use windows::Win32::Foundation::HWND;\nfn thing() {}\n",
        );
        write(
            &root,
            &format!("crates/{WINDOWS_CRATE}/Cargo.toml"),
            "[target.'cfg(windows)'.dependencies]\nwindows = { version = \"0.62\" }\n",
        );
        let audit = audit_at(&root);
        assert!(audit.windows_surface.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_implicit_gate_is_a_violation() {
        let root = tree();
        write(
            &root,
            "crates/app/src/gate.rs",
            "#[cfg(not(target_os = \"freebsd\"))]\nfn linux_path() {}\n",
        );
        let audit = audit_at(&root);
        assert_eq!(audit.implicit_gates.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ungated_linux_apis_are_the_backlog() {
        let root = tree();
        write(&root, "crates/app/src/service.rs", "use zbus;\nfn f() {}\n");
        write(
            &root,
            "crates/app/src/gated.rs",
            "#[cfg(target_os = \"linux\")]\nmod service;\nfn f() {}\n",
        );
        let audit = audit_at(&root);
        assert_eq!(audit.ungated_linux_apis.len(), 1);
        assert!(audit.ungated_linux_apis[0].file.ends_with("service.rs"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
