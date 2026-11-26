use std::time::{Duration, Instant};

use gpui::{Context, Div, InteractiveElement, KeyContext, Keystroke, Stateful, Window};

use super::runtime_state::PendingTerminalAltT;
use crate::features::NyaTermApp;
use crate::models::{NavItem, StartupCommandAction};
use crate::shortcuts::{
    CloseTab, CommandShortcutTarget, CopySelectedConnections, DownloadFiles, DuplicateSession,
    DuplicateSessionWithCommand, LockScreen, ManageSyncGroups, MultiplexSsh,
    MultiplexSshWithCommand, NewLocalTerminal, NewSession, NextTab, NextTerminalGroup, OpenChat,
    OpenLayoutMenu, OpenNewSessionMenu, OpenSettings, PreviousTab, PreviousTerminalGroup,
    QuickSwitch, RenameFile, ResetZoom, SetCompactLayout, SetStandardLayout, ShortcutId,
    ShortcutInvocation, ShowAllCommands, ShowCommandSuggestions, SwitchToTab, TemporarySshLink,
    TerminalClear, TerminalClearAll, TerminalCommandNext, TerminalCommandPrevious,
    TerminalCommandSelect, TerminalCopy, TerminalCopyOrInterrupt, TerminalFind, TerminalLocalMode,
    TerminalPaste, TerminalPasteSelected, TerminalSelectAll, ToggleLeftSidebar,
    ToggleNativeFullscreen, TogglePaneFocus, ToggleRdpFullscreen, ToggleRecording,
    ToggleRightSidebar, ToggleWorkspaceFocus, UploadFile, ZoomIn, ZoomOut,
};
use nyaterm_core::models::workspace_layout::BaseLayoutMode;

const TERMINAL_TIMESTAMP_SEQUENCE_TIMEOUT: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RepeatedAltTPendingAction {
    KeepPending,
    ReplayPending,
    DropPending,
}

fn repeated_alt_t_pending_action(
    in_terminal: bool,
    same_session: bool,
    binding_occupied: bool,
    within_timeout: bool,
) -> RepeatedAltTPendingAction {
    if !in_terminal || !same_session {
        RepeatedAltTPendingAction::DropPending
    } else if !binding_occupied && within_timeout {
        RepeatedAltTPendingAction::KeepPending
    } else {
        RepeatedAltTPendingAction::ReplayPending
    }
}

fn shortcut_interceptor_dispatches(id: ShortcutId) -> bool {
    // In the pinned GPUI fork, stopping an interceptor skips the keymap but
    // still enters low-level key dispatch. Consuming these actions in the
    // keymap returns before that path, avoiding duplicate terminal input.
    !matches!(
        id,
        ShortcutId::TerminalCopy
            | ShortcutId::TerminalPaste
            | ShortcutId::TerminalClear
            | ShortcutId::TerminalClearAll
            | ShortcutId::TerminalCommandPrevious
            | ShortcutId::TerminalCommandNext
            | ShortcutId::TerminalCommandSelect
            | ShortcutId::ToggleWorkspaceFocus
    )
}

impl NyaTermApp {
    pub(in crate::features) fn ensure_shortcut_interceptor(&mut self, cx: &mut Context<Self>) {
        if self.shell.runtime.shortcut_interceptor.is_some() || self.shell.main_window().is_none() {
            return;
        }
        let app = cx.weak_entity();
        let subscription = cx.intercept_keystrokes(move |event, window, cx| {
            let handled = app
                .update(cx, |this, cx| {
                    if this.security.screen_locked() {
                        this.clear_pending_terminal_timestamp_sequence();
                        return false;
                    }
                    // Interceptors run before GPUI's keymap, so this is the only place
                    // that can keep a key being recorded (Ctrl+W, Ctrl+Shift+W, ...)
                    // from also firing the action already bound to it.
                    if this.commands.quick_editor().is_some()
                        && this.commands.quick_shortcut_recorder().is_focused(window)
                    {
                        this.record_quick_command_shortcut(&event.keystroke, window, cx);
                        return true;
                    }
                    if this.settings.keybinding_recording().is_some() {
                        if !this.settings.keybinding_focus().is_focused(window) {
                            return false;
                        }
                        this.record_keybinding_keystroke(&event.keystroke, cx);
                        return true;
                    }
                    // Interceptors run before the keymap's text-input preference.
                    // Honor it here too so AltGr cannot trigger a matching shortcut.
                    if matches!(
                        event.input_preference,
                        gpui::InputPreference::CharacterInput
                    ) {
                        return false;
                    }
                    let window_id = window.window_handle().window_id();
                    let editor_window = this
                        .transfer
                        .editor_window()
                        .is_some_and(|editor| editor.window_id() == window_id);
                    let main_window = this
                        .shell
                        .main_window()
                        .is_some_and(|main| main.window_id() == window_id);
                    if !main_window && !editor_window {
                        return false;
                    }
                    if main_window && this.try_focus_security_search(&event.keystroke, window, cx) {
                        return true;
                    }
                    let command_target = main_window
                        .then(|| {
                            this.commands
                                .shortcut_registry
                                .resolve(&event.keystroke, &event.context_stack)
                        })
                        .flatten();
                    let invocation = (main_window || editor_window)
                        .then(|| {
                            crate::shortcuts::resolve_shortcut_invocation(
                                &event.keystroke,
                                &event.context_stack,
                                cx,
                            )
                        })
                        .flatten();
                    let binding_occupied = command_target.is_some() || invocation.is_some();
                    let in_terminal = crate::shortcuts::terminal_scope_allows(&event.context_stack);
                    let is_alt_t = crate::shortcuts::is_alt_t_keystroke(&event.keystroke);
                    let repeated_alt_t = main_window
                        && in_terminal
                        && is_alt_t
                        && this.shell.runtime.terminal_alt_t_key_down
                        && this.shell.runtime.terminal_alt_t_key_consumed;
                    if main_window && in_terminal && is_alt_t {
                        this.shell.runtime.terminal_alt_t_key_down = true;
                    }
                    let timestamp_sequence_handled = main_window
                        && this.handle_terminal_timestamp_sequence(
                            &event.keystroke,
                            &event.context_stack,
                            binding_occupied,
                            repeated_alt_t,
                            cx,
                        );
                    if timestamp_sequence_handled {
                        if in_terminal && is_alt_t {
                            this.shell.runtime.terminal_alt_t_key_consumed = true;
                        }
                        return true;
                    }
                    if let Some(target) = command_target {
                        match target {
                            CommandShortcutTarget::QuickCommand(id) => {
                                this.apply_quick_command_by_id(&id, false, cx)
                            }
                            CommandShortcutTarget::TerminalMacro(id) => {
                                if let Some(document) = this
                                    .commands
                                    .macros
                                    .catalog
                                    .macros
                                    .iter()
                                    .find(|d| d.id == id)
                                    .cloned()
                                {
                                    this.request_macro_run(document, cx);
                                }
                            }
                        }
                        return true;
                    }
                    let Some(invocation) = invocation else {
                        return false;
                    };
                    // The child editor has no workspace keymap. Resolve only its
                    // font commands here, without consulting the main window tab.
                    if editor_window {
                        return this.execute_editor_font_shortcut(invocation.id, cx);
                    }
                    if !shortcut_interceptor_dispatches(invocation.id) {
                        return false;
                    }
                    this.execute_shortcut_invocation(invocation, window, cx)
                })
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });
        self.shell.runtime.shortcut_interceptor = Some(subscription);
    }

    /// Handles the two-stroke `Alt+T, Alt+T` terminal timestamp toggle.
    ///
    /// A bare first stroke is held for one second. If the sequence is not completed,
    /// it is replayed to the originating session. Existing shortcut bindings always
    /// win over this sequence, and leaving terminal focus discards the held stroke.
    /// Returns true when the keystroke was consumed.
    fn handle_terminal_timestamp_sequence(
        &mut self,
        keystroke: &Keystroke,
        context_stack: &[KeyContext],
        binding_occupied: bool,
        repeated_alt_t: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let in_terminal = crate::shortcuts::terminal_scope_allows(context_stack);
        let is_alt_t = crate::shortcuts::is_alt_t_keystroke(keystroke);
        let active_session_id = self.session.active_id().map(str::to_owned);

        if repeated_alt_t {
            if let Some(pending) = self.shell.runtime.pending_terminal_alt_t.take() {
                let same_session =
                    active_session_id.as_deref() == Some(pending.session_id.as_str());
                match repeated_alt_t_pending_action(
                    in_terminal,
                    same_session,
                    binding_occupied,
                    pending.started_at.elapsed() <= TERMINAL_TIMESTAMP_SEQUENCE_TIMEOUT,
                ) {
                    RepeatedAltTPendingAction::KeepPending => {
                        self.shell.runtime.pending_terminal_alt_t = Some(pending);
                        return true;
                    }
                    RepeatedAltTPendingAction::ReplayPending => {
                        self.forward_pending_terminal_alt_t(pending, cx);
                    }
                    RepeatedAltTPendingAction::DropPending => {}
                }
            }
            // Interceptors omit `KeyDownEvent::is_held`, so use the physical key-up
            // to distinguish this repeat. Consume all repeats of a stroke already
            // claimed by the sequence, including those arriving after its timeout.
            return true;
        }

        if let Some(pending) = self.shell.runtime.pending_terminal_alt_t.take() {
            if !in_terminal {
                // Do not replay a terminal key into a dialog or another input field.
                return false;
            }
            let same_session = active_session_id.as_deref() == Some(pending.session_id.as_str());
            if same_session
                && !binding_occupied
                && is_alt_t
                && pending.started_at.elapsed() <= TERMINAL_TIMESTAMP_SEQUENCE_TIMEOUT
            {
                self.toggle_terminal_timestamps(cx);
                return true;
            }
            if same_session {
                self.forward_pending_terminal_alt_t(pending, cx);
            }
        }

        if in_terminal
            && !binding_occupied
            && is_alt_t
            && let Some(session_id) = active_session_id
        {
            self.start_pending_terminal_alt_t(session_id, keystroke.clone(), cx);
            return true;
        }
        false
    }

    fn start_pending_terminal_alt_t(
        &mut self,
        session_id: String,
        keystroke: Keystroke,
        cx: &mut Context<Self>,
    ) {
        self.shell.runtime.terminal_alt_t_sequence_generation = self
            .shell
            .runtime
            .terminal_alt_t_sequence_generation
            .wrapping_add(1);
        let generation = self.shell.runtime.terminal_alt_t_sequence_generation;
        self.shell.runtime.pending_terminal_alt_t = Some(PendingTerminalAltT {
            session_id,
            keystroke,
            started_at: Instant::now(),
            generation,
        });
        Self::arm_terminal_timestamp_timeout(generation, TERMINAL_TIMESTAMP_SEQUENCE_TIMEOUT, cx);
    }

    fn arm_terminal_timestamp_timeout(generation: u64, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                this.expire_pending_terminal_alt_t(generation, cx);
            });
        })
        .detach();
    }

    fn expire_pending_terminal_alt_t(&mut self, generation: u64, cx: &mut Context<Self>) {
        let Some(pending) = self.shell.runtime.pending_terminal_alt_t.as_ref() else {
            return;
        };
        if pending.generation != generation {
            return;
        }
        let remaining =
            TERMINAL_TIMESTAMP_SEQUENCE_TIMEOUT.saturating_sub(pending.started_at.elapsed());
        if !remaining.is_zero() {
            Self::arm_terminal_timestamp_timeout(generation, remaining, cx);
            return;
        }

        let pending = self
            .shell
            .runtime
            .pending_terminal_alt_t
            .take()
            .expect("pending Alt+T was checked above");
        if self.terminal.input_focus_is_active()
            && !self.security.screen_locked()
            && self.session.active_id() == Some(pending.session_id.as_str())
        {
            self.forward_pending_terminal_alt_t(pending, cx);
        }
    }

    fn forward_pending_terminal_alt_t(
        &mut self,
        pending: PendingTerminalAltT,
        cx: &mut Context<Self>,
    ) {
        let bytes = self.terminal_alt_t_bytes_for_session(&pending.session_id, &pending.keystroke);
        self.send_terminal_input_to_session(pending.session_id, bytes, cx);
    }

    /// Discard a delayed stroke while preserving physical key tracking. Session
    /// switches may happen before the key-up, and repeats must stay consumed.
    pub(in crate::features) fn discard_pending_terminal_timestamp_sequence(&mut self) {
        self.shell.runtime.pending_terminal_alt_t = None;
    }

    pub(in crate::features) fn clear_pending_terminal_timestamp_sequence(&mut self) {
        self.discard_pending_terminal_timestamp_sequence();
        self.shell.runtime.terminal_alt_t_key_down = false;
        self.shell.runtime.terminal_alt_t_key_consumed = false;
    }

    /// Whether a held Alt+T was typed into one of the given sessions.
    pub(in crate::features) fn pending_terminal_alt_t_matches(&self, sessions: &[String]) -> bool {
        self.shell
            .runtime
            .pending_terminal_alt_t
            .as_ref()
            .is_some_and(|pending| sessions.iter().any(|id| id == &pending.session_id))
    }

    pub(in crate::features) fn terminal_timestamp_alt_t_key_up(
        &mut self,
        keystroke: &Keystroke,
    ) -> bool {
        if !keystroke.key.eq_ignore_ascii_case("t") {
            return false;
        }

        self.shell.runtime.terminal_alt_t_key_down = false;
        std::mem::take(&mut self.shell.runtime.terminal_alt_t_key_consumed)
    }

    fn execute_editor_font_shortcut(&mut self, id: ShortcutId, cx: &mut Context<Self>) -> bool {
        if self.security.screen_locked() {
            return false;
        }
        match id {
            ShortcutId::ZoomIn => self.adjust_transfer_internal_editor_font_size(1, cx),
            ShortcutId::ZoomOut => self.adjust_transfer_internal_editor_font_size(-1, cx),
            ShortcutId::ResetZoom => self.reset_transfer_internal_editor_font_size(cx),
            _ => return false,
        }
        true
    }

    pub(in crate::features) fn execute_shortcut_invocation(
        &mut self,
        invocation: ShortcutInvocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.commands.automation.window.is_open_or_pending()
            && invocation.id != ShortcutId::LockScreen
        {
            return true;
        }
        // Native menu accelerators use the same semantic actions as the keymap.
        // Recheck lifecycle and lock state before either dispatch path executes.
        if cfg!(target_os = "macos")
            && self
                .desktop_controller
                .as_ref()
                .and_then(|controller| controller.upgrade())
                .is_some_and(|controller| {
                    !controller
                        .read(cx)
                        .workspace_menu_commands_ready(self.workspace_id, cx)
                })
        {
            return false;
        }
        use crate::features::layout::title_bar::definition::TitleMenuCommand;
        match invocation.id {
            ShortcutId::TerminalCopy => {
                self.execute_title_menu_command(&TitleMenuCommand::TerminalCopy, window, cx)
            }
            ShortcutId::TerminalPaste => {
                self.execute_title_menu_command(&TitleMenuCommand::TerminalPaste, window, cx)
            }
            ShortcutId::TerminalPasteSelected => {
                if let Some(text) = self.selected_terminal_text() {
                    self.paste_terminal_text(text, window, cx);
                }
            }
            ShortcutId::TerminalFind => {
                self.execute_title_menu_command(&TitleMenuCommand::TerminalFind, window, cx)
            }
            ShortcutId::TerminalClear => {
                self.execute_title_menu_command(&TitleMenuCommand::TerminalClear, window, cx)
            }
            ShortcutId::TerminalClearAll => self.clear_terminal(cx),
            ShortcutId::TerminalCommandPrevious => self.navigate_terminal_command(
                nyaterm_terminal::command_navigation::CommandNavigationAction::Previous,
                cx,
            ),
            ShortcutId::TerminalCommandNext => self.navigate_terminal_command(
                nyaterm_terminal::command_navigation::CommandNavigationAction::Next,
                cx,
            ),
            ShortcutId::TerminalCommandSelect => self.navigate_terminal_command(
                nyaterm_terminal::command_navigation::CommandNavigationAction::Select,
                cx,
            ),
            ShortcutId::TerminalSelectAll => {
                self.execute_title_menu_command(&TitleMenuCommand::TerminalSelectAll, window, cx)
            }
            ShortcutId::TerminalLocalMode => self.toggle_terminal_local_mode(cx),
            ShortcutId::ManageSyncGroups => {
                self.execute_title_menu_command(&TitleMenuCommand::ManageSyncGroups, window, cx)
            }
            ShortcutId::ShowCommandSuggestions => self.show_manual_command_suggestions(cx),
            ShortcutId::ToggleRecording => self.toggle_active_session_recording(cx),
            ShortcutId::NewSession => {
                self.execute_title_menu_command(&TitleMenuCommand::NewSession, window, cx)
            }
            ShortcutId::OpenNewSessionMenu => {
                if self.session.active_id().is_some() {
                    let anchor = self
                        .current_terminal_group()
                        .as_deref()
                        .map(|id| {
                            crate::features::shell::NewSessionMenuAnchor::TerminalLeaf(
                                id.to_string(),
                            )
                        })
                        .unwrap_or(crate::features::shell::NewSessionMenuAnchor::MainTabStrip);
                    self.open_new_session_menu(anchor, cx);
                }
            }
            ShortcutId::TemporarySshLink => self.open_temporary_ssh_link_dialog(window, cx),
            ShortcutId::QuickSwitch => {
                self.execute_title_menu_command(&TitleMenuCommand::QuickSwitch, window, cx)
            }
            ShortcutId::NewLocalTerminal => self.start_local_session(window, cx),
            ShortcutId::CloseTab => self.close_active_session(window, cx),
            ShortcutId::NextTab | ShortcutId::PreviousTab => {
                self.select_relative_session(
                    if invocation.id == ShortcutId::NextTab {
                        1
                    } else {
                        -1
                    },
                    cx,
                );
                self.focus_active_workspace_surface(window, cx);
            }
            ShortcutId::NextTerminalGroup => self.select_relative_terminal_group(1, window, cx),
            ShortcutId::PreviousTerminalGroup => {
                self.select_relative_terminal_group(-1, window, cx)
            }
            ShortcutId::SwitchToTab => {
                let index = invocation.tab_index.unwrap_or(1);
                let index = if index == 9 {
                    self.terminal_group_tab_count().saturating_sub(1)
                } else {
                    index.saturating_sub(1)
                };
                self.select_session_index(index, cx);
                self.focus_active_workspace_surface(window, cx);
            }
            ShortcutId::DuplicateSession => self.duplicate_active_session(window, cx),
            ShortcutId::MultiplexSsh => self.multiplex_active_ssh_session(window, cx),
            ShortcutId::DuplicateSessionWithCommand => self.open_startup_command_dialog(window, cx),
            ShortcutId::MultiplexSshWithCommand => {
                self.open_startup_command_dialog_for(StartupCommandAction::Multiplex, window, cx)
            }
            ShortcutId::ToggleLeftSidebar => {
                self.execute_title_menu_command(&TitleMenuCommand::ToggleLeftSidebar, window, cx)
            }
            ShortcutId::ToggleRightSidebar => {
                self.execute_title_menu_command(&TitleMenuCommand::ToggleRightSidebar, window, cx)
            }
            ShortcutId::TogglePaneFocus => {
                if self.session.active_id().is_some()
                    && !self.active_workspace_tab().is_some_and(|key| {
                        !crate::models::WorkspaceTabId::from_layout_key(&key).is_session()
                    })
                {
                    self.shell
                        .set_pane_focus_mode(!self.shell.pane_focus_mode());
                    self.sync_terminal_frame_snapshot_priority();
                    cx.notify();
                }
            }
            ShortcutId::OpenLayoutMenu => {
                self.shell.close_root_menus();
                self.shell.set_workspace_layout_menu_open(true);
                cx.notify();
            }
            ShortcutId::ToggleWorkspaceFocus => {
                self.toggle_workspace_focus(cx);
                self.focus_active_workspace_surface(window, cx);
            }
            ShortcutId::SetStandardLayout => {
                self.set_workspace_layout_mode(BaseLayoutMode::Standard, cx);
                self.focus_active_workspace_surface(window, cx);
            }
            ShortcutId::SetCompactLayout => {
                self.set_workspace_layout_mode(BaseLayoutMode::Compact, cx);
                self.focus_active_workspace_surface(window, cx);
            }
            ShortcutId::ToggleNativeFullscreen => {
                // RDP fullscreen is owned solely by Ctrl+Shift+Alt+F11. F11 keeps
                // its ordinary native fullscreen behaviour for the workspace and
                // never unwinding an RDP fullscreen session.
                if !self.has_remote_desktop_fullscreen() {
                    window.toggle_fullscreen();
                    cx.notify();
                }
            }
            ShortcutId::ToggleRdpFullscreen => {
                // Exit takes precedence even if the active tab changed while
                // the remote session owns fullscreen.
                if self.has_remote_desktop_fullscreen() {
                    self.exit_remote_desktop_fullscreen(cx);
                } else if let Some(session_id) = self.session.active_id().map(str::to_string)
                    && self.remote_desktop_fullscreen_supported(&session_id)
                {
                    self.toggle_remote_desktop_fullscreen(&session_id, window, cx);
                }
            }
            ShortcutId::ZoomIn => {
                self.execute_title_menu_command(&TitleMenuCommand::ZoomIn, window, cx)
            }
            ShortcutId::ZoomOut => {
                self.execute_title_menu_command(&TitleMenuCommand::ZoomOut, window, cx)
            }
            ShortcutId::ResetZoom => {
                self.execute_title_menu_command(&TitleMenuCommand::ResetZoom, window, cx)
            }
            ShortcutId::OpenSettings => {
                self.execute_title_menu_command(&TitleMenuCommand::OpenSettings, window, cx)
            }
            ShortcutId::OpenChat => {
                self.ensure_panel_open(NavItem::AiAssistant, cx);
                window.focus(self.ai.chat_focus(), cx);
                self.shell.set_status("AI panel focused".to_string());
                cx.notify();
            }
            ShortcutId::ShowAllCommands => {
                self.toggle_quick_commands_panel(window, cx);
            }
            ShortcutId::RenameFile => {
                if self.selected_transfer_entries().len() == 1
                    && self.session.active_file_browser_backend().is_some()
                    && !self.transfer.rename_dialog_is_open()
                {
                    self.open_transfer_rename_dialog(window, cx);
                }
            }
            ShortcutId::UploadFile => self.upload_transfer_browser_files_shortcut(cx),
            ShortcutId::DownloadFiles => self.download_transfer_browser_files_shortcut(window, cx),
            ShortcutId::CopySelectedConnections => self.copy_selected_connections(cx),
            ShortcutId::LockScreen => self.lock_app(window, cx),
        }
        true
    }

    pub(in crate::features) fn with_shortcut_action_handlers(
        &mut self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        macro_rules! direct_handler {
            ($action:ty, $id:ident) => {
                cx.listener(|this, _: &$action, window, cx| {
                    this.execute_shortcut_invocation(
                        ShortcutInvocation {
                            id: ShortcutId::$id,
                            tab_index: None,
                        },
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                })
            };
        }

        let root = root.on_action(
            cx.listener(|this, _: &TerminalCopyOrInterrupt, window, cx| {
                if this.terminal.input_focus().is_focused(window)
                    && this
                        .session
                        .active_id()
                        .is_some_and(|id| this.terminal_has_selection_for_session(id))
                {
                    this.execute_shortcut_invocation(
                        ShortcutInvocation {
                            id: ShortcutId::TerminalCopy,
                            tab_index: None,
                        },
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                } else {
                    // The keymap's NoAction guard has removed inherited UI Copy.
                    // Propagating reaches the original KeyDown, never a synthetic SIGINT.
                    cx.propagate();
                }
            }),
        );
        root.on_action(direct_handler!(TerminalCopy, TerminalCopy))
            .on_action(direct_handler!(TerminalPaste, TerminalPaste))
            .on_action(direct_handler!(
                TerminalPasteSelected,
                TerminalPasteSelected
            ))
            .on_action(direct_handler!(TerminalFind, TerminalFind))
            .on_action(direct_handler!(TerminalClear, TerminalClear))
            .on_action(direct_handler!(TerminalClearAll, TerminalClearAll))
            .on_action(direct_handler!(
                TerminalCommandPrevious,
                TerminalCommandPrevious
            ))
            .on_action(direct_handler!(TerminalCommandNext, TerminalCommandNext))
            .on_action(direct_handler!(
                TerminalCommandSelect,
                TerminalCommandSelect
            ))
            .on_action(direct_handler!(TerminalSelectAll, TerminalSelectAll))
            .on_action(direct_handler!(TerminalLocalMode, TerminalLocalMode))
            .on_action(direct_handler!(ManageSyncGroups, ManageSyncGroups))
            .on_action(direct_handler!(
                ShowCommandSuggestions,
                ShowCommandSuggestions
            ))
            .on_action(direct_handler!(ToggleRecording, ToggleRecording))
            .on_action(direct_handler!(NewSession, NewSession))
            .on_action(direct_handler!(OpenNewSessionMenu, OpenNewSessionMenu))
            .on_action(direct_handler!(TemporarySshLink, TemporarySshLink))
            .on_action(direct_handler!(QuickSwitch, QuickSwitch))
            .on_action(direct_handler!(NewLocalTerminal, NewLocalTerminal))
            .on_action(direct_handler!(CloseTab, CloseTab))
            .on_action(direct_handler!(NextTab, NextTab))
            .on_action(direct_handler!(PreviousTab, PreviousTab))
            .on_action(direct_handler!(NextTerminalGroup, NextTerminalGroup))
            .on_action(direct_handler!(
                PreviousTerminalGroup,
                PreviousTerminalGroup
            ))
            .on_action(cx.listener(|this, action: &SwitchToTab, window, cx| {
                this.execute_shortcut_invocation(
                    ShortcutInvocation {
                        id: ShortcutId::SwitchToTab,
                        tab_index: Some(action.index),
                    },
                    window,
                    cx,
                );
                cx.stop_propagation();
            }))
            .on_action(direct_handler!(DuplicateSession, DuplicateSession))
            .on_action(direct_handler!(MultiplexSsh, MultiplexSsh))
            .on_action(direct_handler!(
                DuplicateSessionWithCommand,
                DuplicateSessionWithCommand
            ))
            .on_action(direct_handler!(
                MultiplexSshWithCommand,
                MultiplexSshWithCommand
            ))
            .on_action(direct_handler!(ToggleLeftSidebar, ToggleLeftSidebar))
            .on_action(direct_handler!(ToggleRightSidebar, ToggleRightSidebar))
            .on_action(direct_handler!(TogglePaneFocus, TogglePaneFocus))
            .on_action(direct_handler!(OpenLayoutMenu, OpenLayoutMenu))
            .on_action(direct_handler!(ToggleWorkspaceFocus, ToggleWorkspaceFocus))
            .on_action(direct_handler!(SetStandardLayout, SetStandardLayout))
            .on_action(direct_handler!(SetCompactLayout, SetCompactLayout))
            .on_action(direct_handler!(
                ToggleNativeFullscreen,
                ToggleNativeFullscreen
            ))
            .on_action(direct_handler!(ToggleRdpFullscreen, ToggleRdpFullscreen))
            .on_action(direct_handler!(ZoomIn, ZoomIn))
            .on_action(direct_handler!(ZoomOut, ZoomOut))
            .on_action(direct_handler!(ResetZoom, ResetZoom))
            .on_action(direct_handler!(OpenSettings, OpenSettings))
            .on_action(direct_handler!(OpenChat, OpenChat))
            .on_action(direct_handler!(ShowAllCommands, ShowAllCommands))
            .on_action(direct_handler!(RenameFile, RenameFile))
            .on_action(direct_handler!(UploadFile, UploadFile))
            .on_action(direct_handler!(DownloadFiles, DownloadFiles))
            .on_action(direct_handler!(
                CopySelectedConnections,
                CopySelectedConnections
            ))
            .on_action(direct_handler!(LockScreen, LockScreen))
    }
}

#[cfg(test)]
mod tests {
    use crate::shortcuts::ShortcutId;

    use super::{
        RepeatedAltTPendingAction, repeated_alt_t_pending_action, shortcut_interceptor_dispatches,
    };

    #[test]
    fn repeated_alt_t_does_not_complete_a_timestamp_sequence() {
        assert_eq!(
            repeated_alt_t_pending_action(true, true, false, true),
            RepeatedAltTPendingAction::KeepPending,
        );
        assert_eq!(
            repeated_alt_t_pending_action(true, true, false, false),
            RepeatedAltTPendingAction::ReplayPending,
        );
        assert_eq!(
            repeated_alt_t_pending_action(true, true, true, true),
            RepeatedAltTPendingAction::ReplayPending,
        );
        assert_eq!(
            repeated_alt_t_pending_action(false, true, false, true),
            RepeatedAltTPendingAction::DropPending,
        );
        assert_eq!(
            repeated_alt_t_pending_action(true, false, false, true),
            RepeatedAltTPendingAction::DropPending,
        );
    }

    #[test]
    fn terminal_clear_is_dispatched_only_by_the_keymap() {
        assert!(!shortcut_interceptor_dispatches(ShortcutId::TerminalClear));
        assert!(shortcut_interceptor_dispatches(ShortcutId::TerminalFind));
    }

    #[test]
    fn local_copy_and_paste_are_dispatched_only_by_the_keymap() {
        // Keymap consumption returns before low-level key dispatch. Keep copy
        // and paste on that path so the canvas cannot encode their local chords
        // as `CSI 2;5~` / `CSI 2;2~`.
        assert!(!shortcut_interceptor_dispatches(ShortcutId::TerminalCopy));
        assert!(!shortcut_interceptor_dispatches(ShortcutId::TerminalPaste));
    }
}
