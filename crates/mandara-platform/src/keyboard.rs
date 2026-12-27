//! Keyboard layout contracts (the port plan's P2.4 first service batch).
//!
//! Linux switches layouts through the compositor (xkbcommon state); Windows
//! carries the layouts itself (`GetKeyboardLayoutList`,
//! `ActivateKeyboardLayout`), and announces changes as the input-language
/// message the events window sees. `id` is the platform's layout handle as
//! an integer (an XKB layout index on Linux, an `HKL` on Windows); it is
//! only meaningful to the host that handed it out.

/// One installed keyboard layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardLayout {
    /// The platform's handle for this layout.
    pub id: usize,
    /// Its display name ("English (United States)", "العربية").
    pub name: String,
}

/// Lists and switches the user's keyboard layouts.
pub trait KeyboardLayoutsHost {
    /// Every installed layout, in the system's order.
    fn keyboard_layouts(&self) -> crate::Result<Vec<KeyboardLayout>>;

    /// Makes `layout` the active one (the layout switcher's click).
    fn activate_keyboard_layout(&self, layout: &KeyboardLayout) -> crate::Result<()>;
}
