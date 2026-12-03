use gpui::{Context, KeyDownEvent, Window};

use crate::features::NyaTermApp;

impl NyaTermApp {
    pub(in crate::features) fn handle_global_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.cancel_internal_drag_on_escape(event, window, cx) {
            return true;
        }
        if self.security.screen_locked() {
            return false;
        }

        if self.try_focus_settings_search(event, window, cx) {
            return true;
        }

        if event.keystroke.key.as_str() == "escape" && self.dismiss_action_link_menu(window, cx) {
            return true;
        }

        // Escape is deliberately left alone in pane fullscreen. A running program
        // such as vim uses it to leave insert mode, and consuming it here would
        // also drop the pane out of fullscreen. Leave the mode with its toggle
        // shortcut or the context menu item instead.

        if event.keystroke.key.as_str() == "escape" && self.translation.dialog_is_open() {
            self.close_translation_dialog(window, cx);
            return true;
        }

        // Dismiss strip menus with Escape (Tauri dropdown dismiss).
        if event.keystroke.key.as_str() == "escape"
            && (self.shell.open_tabs_menu_is_open() || self.shell.new_session_menu_is_open())
        {
            self.close_open_tabs_menu(cx);
            self.close_new_session_menu(cx);
            return true;
        }

        if event.keystroke.key.as_str() == "escape" && self.close_last_floating_panel(cx) {
            return true;
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext as _, Context, IntoElement, KeyDownEvent, Keystroke, Render, TestAppContext,
        Window, div,
    };
    use nyaterm_core::test_support::TestTempDir;

    use crate::features::test_support::app_with_visible_local_session;

    struct EmptyView;
    impl Render for EmptyView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[test]
    fn escape_in_pane_fullscreen_is_left_for_the_terminal() {
        let root = TestTempDir::new("nyaterm-pane-focus-escape");
        let mut cx = TestAppContext::single();
        let _cleanup = crate::test_support::TestAppCleanup::new(&cx);
        let app = app_with_visible_local_session(&mut cx, root.path(), "local");
        app.update(&mut cx, |app, cx| {
            app.sync_component_theme(cx);
            app.toggle_pane_focus_mode(cx);
            assert!(app.shell.pane_focus_mode());
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|_| EmptyView);
            nyaterm_ui::nya_root(view, window, cx)
        });
        let event = KeyDownEvent {
            keystroke: Keystroke::parse("escape").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        let handled = cx.update(|window, cx| {
            app.update(cx, |app, cx| app.handle_global_shortcut(&event, window, cx))
        });
        assert!(!handled, "escape must fall through to the terminal");
        app.read_with(cx, |app, _| {
            assert!(
                app.shell.pane_focus_mode(),
                "escape must not leave pane fullscreen"
            );
        });
    }
}
