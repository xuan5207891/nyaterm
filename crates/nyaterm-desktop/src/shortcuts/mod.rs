//! Typed shortcut registry, binding grammar, resolution and GPUI installation.
mod actions;
mod binding;
mod browser_accelerators;
mod gpui_keymap;
mod registry;
mod resolution;

pub(crate) use actions::{
    CloseTab, CopySelectedConnections, DownloadFiles, DuplicateSession,
    DuplicateSessionWithCommand, LockScreen, ManageSyncGroups, MultiplexSsh,
    MultiplexSshWithCommand, NewLocalTerminal, NewSession, NextTab, NextTerminalGroup, OpenChat,
    OpenLayoutMenu, OpenNewSessionMenu, OpenSettings, PreviousTab, PreviousTerminalGroup,
    QuickSwitch, RenameFile, ResetZoom, SetCompactLayout, SetStandardLayout, ShowAllCommands,
    ShowCommandSuggestions, SwitchToTab, TemporarySshLink, TerminalClear, TerminalClearAll,
    TerminalCommandNext, TerminalCommandPrevious, TerminalCommandSelect, TerminalCopy,
    TerminalCopyOrInterrupt, TerminalFind, TerminalLocalMode, TerminalPaste, TerminalPasteSelected,
    TerminalSelectAll, ToggleLeftSidebar, ToggleNativeFullscreen, TogglePaneFocus,
    ToggleRdpFullscreen, ToggleRecording, ToggleRightSidebar, ToggleWorkspaceFocus, UploadFile,
    ZoomIn, ZoomOut,
};
pub(crate) use binding::{
    ShortcutBinding, compact_indexed_hotkey_keystrokes_for_display, format_hotkey_for_display,
    format_label_with_shortcut, hotkey_keystrokes_for_display, keystroke_to_hotkey_string,
};
pub(crate) use browser_accelerators::{browser_accelerators, resolve_accelerator};
pub(crate) use gpui_keymap::{init, keymap_revision, rebuild_keymap, resolve_shortcut_invocation};
pub(crate) use registry::{
    FILE_EXPLORER_KEY_CONTEXT, RDP_FULLSCREEN_KEY_CONTEXT, SCREEN_LOCKED_KEY_CONTEXT,
    SHORTCUT_CATEGORIES, SHORTCUT_REGISTRY, ShortcutCategory, ShortcutDefinition, ShortcutId,
    ShortcutNativeStatus, WORKSPACE_KEY_CONTEXT,
};
pub(crate) use resolution::{
    CommandShortcutRegistry, CommandShortcutTarget, ResolvedKeymap, ShortcutDiagnosticKind,
    ShortcutInvocation, append_shortcut_binding, conflicting_shortcut, reset_known_overrides,
    shortcut_keys_for, validate_command_shortcut,
};

use gpui::{KeyContext, Keystroke};

use binding::normalize_key_name;
use registry::ShortcutScope;
use resolution::scope_allows;

/// Display label for the two-stroke `Alt+T, Alt+T` terminal timestamp toggle.
/// The sequence is handled by the keystroke interceptor, not the registry, so it
/// is fixed rather than rebindable.
pub(crate) const TERMINAL_TIMESTAMP_SEQUENCE_LABEL: &str = "Alt+T, Alt+T";

/// True for a bare Alt+T keystroke (no other modifiers).
pub(crate) fn is_alt_t_keystroke(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    modifiers.alt
        && !modifiers.control
        && !modifiers.platform
        && !modifiers.shift
        && !modifiers.function
        && normalize_key_name(&keystroke.key) == "t"
}

/// Whether terminal-scoped shortcuts may run for the given key context stack.
pub(crate) fn terminal_scope_allows(context_stack: &[KeyContext]) -> bool {
    scope_allows(ShortcutScope::Terminal, context_stack)
}

#[cfg(test)]
mod tests;
