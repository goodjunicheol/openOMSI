//! What the window's keyboard, mouse and focus events do.

use super::*;

impl App {
    pub(super) fn window_resized(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        if let (Some(s), Some(r)) = (self.gfx.surface.as_mut(), self.renderer.as_ref()) {
            s.resize(r, size.width, size.height);
        }
        // (minimised, Windows makes the window 0 x 0)
        let hidden = size.width == 0 || size.height == 0;
        if hidden && !self.gfx.window_hidden {
            self.input_lost();
        }
        self.gfx.window_hidden = hidden;
    }

    pub(super) fn focus_lost(&mut self) {
        self.finish_vr_nav_edit();
        self.input.window_focused = false;
        self.input.touch.clear_camera_arrows();
        if let Some(ctl) = self.input.controllers.as_mut() {
            ctl.window_focus(false, self.settings.ctrl_background);
        }
        #[cfg(windows)]
        {
            self.xr.vr_cursor_physical = None;
            self.xr.vr_cursor_warp_pending = None;
        }
        // No key-up reaches us for whatever was held when focus left (alt-tab, a
        // click outside the window, an OS dialog popping up): without this, a held
        // modifier got "stuck" and made the next plain key press look like it was
        // held with that modifier - Shift got stuck this way once, and a plain `W`
        // (throttle in the wasd preset) was then read as Shift+W, OMSI's own wiper
        // key, toggling the wipers on every press instead of driving. The vehicle's
        // own keys, a door button, a switch held with the mouse and the mouse
        // steering's throttle went on as well, with the window minimised.
        self.input_lost();
        self.wait_in_menu();
    }

    pub(super) fn key_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: winit::event::KeyEvent,
    ) {
        let pressed = event.state == ElementState::Pressed;
        let typed = event.text.as_deref().filter(|_| pressed);
        // a plugin's text field being typed into takes the keys pressed (their
        // releases go on, so that nothing held stays held)
        if let (PhysicalKey::Code(code), true) = (event.physical_key, pressed) {
            if self.integrations.plugin_typing_key(code, typed)
                || self.devtools_typing(code, typed)
                || self.settings_search_key(code, typed)
                // the game's panels: the field typed into, Esc closing the one on top
                || self.game_panel_key(code, typed)
            {
                return;
            }
        }
        if typed.is_some_and(|text| self.menu_field_text(text)) {
            return;
        }
        // a MileZero song request being typed takes the keyboard
        if self.milezero_typing(&event) {
            return;
        }
        // '/' opens the chat's input box wherever the keyboard has it (the key
        // itself is then swallowed by the chat) - but not Numpad ÷, OMSI's stock
        // front door key (keyboard.cfg `bus_doorfront0 181`)
        // (only while `chat_open` is on its own key: one the player moved it to is
        // the only one, #130)
        if typed == Some("/")
            && event.physical_key != PhysicalKey::Code(KeyCode::NumpadDivide)
            && self.input.game_keys.iter().any(|b| {
                b.action.eq_ignore_ascii_case("chat_open") && b.scan_code == 53 && b.chord() == 0
            })
            && self.net.lan.is_some()
            && !lan::chat_open(&self.net.remotes)
        {
            self.net.remotes.chat.open();
            if let PhysicalKey::Code(code) = event.physical_key {
                lan::chat_swallow(
                    &mut self.net.remotes,
                    crate::app_impl::lan_tick::chat_key_of(code),
                );
            }
            return;
        }
        // what is typed into an open LAN chat line (the key itself goes on to on_key)
        if let (Some(text), true) = (typed, lan::chat_open(&self.net.remotes)) {
            lan::chat_type(&mut self.net.remotes, text);
        }
        // (a release is never a repeat, and on Windows the second of Num4 and Left
        // held together is pressed, not repeated: `keys::key_repeat`, #1830)
        let repeat = match event.physical_key {
            PhysicalKey::Code(code) => {
                crate::keys::key_repeat(code, pressed, event.repeat, cfg!(windows), |k| {
                    self.input.keys.contains(&k)
                })
            }
            _ => event.repeat && pressed,
        };
        // (the Lua plugins' `key` event; a key held down repeats nothing)
        if let (PhysicalKey::Code(code), false) = (event.physical_key, repeat) {
            if self.integrations.plugin_keys.len() < 64 {
                self.integrations.plugin_keys.push(plugin_key_event(
                    code,
                    pressed,
                    &self.input.keys,
                ));
            }
        }
        // a phone's back key is Escape (the game menu, out of the city map ...)
        let physical = match event.physical_key {
            PhysicalKey::Code(KeyCode::BrowserBack) => PhysicalKey::Code(KeyCode::Escape),
            k => k,
        };
        if let PhysicalKey::Code(code) = physical {
            self.on_key(event_loop, code, pressed, repeat);
        }
    }

    /// (edited build) What an input method composed - Korean, Japanese, Chinese - and handed
    /// over whole (`Ime::Commit`): typed into the field open, as the keys' own text would be.
    /// Without it, a Hangul syllable put together in the IME went nowhere.
    pub(crate) fn ime_commit(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // (no key went down for it: one that none of the fields takes as a command)
        let code = KeyCode::F24;
        if self.integrations.plugin_typing_key(code, Some(text))
            || self.devtools_typing(code, Some(text))
            || self.settings_search_key(code, Some(text))
            || self.game_panel_key(code, Some(text))
        {
            return;
        }
        if self.menu_field_text(text) {
            return;
        }
        if lan::chat_open(&self.net.remotes) {
            lan::chat_type(&mut self.net.remotes, text);
        }
    }

    /// (edited build) Whether a text field has the keyboard now: the input method is on
    /// only then (on while driving, it took the keys of a Korean layout for its syllables).
    pub(crate) fn wants_text(&self) -> bool {
        let m = &self.menus;
        crate::shell::pause::search::focused(&self.shell) && m.game_menu.is_some()
            || self.game_panel_typing()
            || m.menu_edit.is_some()
            || m.menu_edit_icao
            || m.menu_edit_ws_host.is_some()
            || m.menu_edit_number
            || m.menu_edit_ident
            || lan::chat_open(&self.net.remotes)
    }

    /// The input method switched on and off with the fields (once a frame; only when that
    /// changes, so the menus that switch it themselves keep doing so).
    pub(crate) fn sync_ime(&mut self) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static LAST: AtomicU8 = AtomicU8::new(2);
        let want = self.wants_text() as u8;
        if LAST.swap(want, Ordering::Relaxed) != want {
            crate::platform::text_input(self.window.as_deref(), want == 1);
        }
    }

    /// `text` typed into the menu's open field; true when the key goes no further.
    fn menu_field_text(&mut self, text: &str) -> bool {
        if self.menus.menu_edit_icao {
            self.icao_edit_text(text);
        }
        if self.menus.menu_edit_ws_host.is_some() {
            self.ws_host_edit_text(text);
        }
        if self.menus.menu_edit_number {
            self.number_edit_text(text);
        }
        if self.menus.menu_edit_ident {
            self.ident_edit_text(text);
        }
        // Route numbers are free display text in OMSI. Take the text produced by
        // the keyboard layout (rather than only the physical key) so '-', shifted
        // symbols and non-US layouts reach the destination display unchanged.
        if self.menus.menu_edit.is_some()
            && !self.menus.menu_edit_icao
            && self.menus.menu_edit_ws_host.is_none()
            && (self.menus.menu_edit_search
                || matches!(
                    self.menus.list_kind,
                    Some(
                        crate::game_lists::ListKind::RouteNumbers
                            | crate::game_lists::ListKind::SaveSlots
                    )
                ))
            && text
                .chars()
                .any(|c| !c.is_control() || (self.menus.menu_edit_search && c == '\n'))
        {
            self.route_edit_text(text);
            return true;
        }
        false
    }

    /// In VR right-click zooms; with mouse steering it first releases the steering.
    /// On the desktop a right-drag zooms, as in OMSI (`on_right`).
    pub(super) fn right_mouse_button(&mut self, pressed: bool) {
        if let Some(edit) = self.xr.vr_nav_edit.as_mut() {
            edit.rotating = pressed;
            return;
        }
        if self.menus.navigator.as_ref().is_some_and(|n| n.map_open()) {
            return;
        }
        if self.vr_active() {
            #[cfg(windows)]
            if pressed && self.menus.game_menu.is_none() && self.menus.chooser.is_none() {
                if self.input.mouse_drive {
                    self.set_mouse_drive(false);
                    self.service_msg = Some(("Mouse steering off".into(), 3.0));
                } else {
                    self.xr.vr_zoom_active = !self.xr.vr_zoom_active;
                }
            }
        } else {
            self.on_right(pressed);
        }
    }

    /// The middle button - the wheel pressed - turns the view as well: OMSI's pan.
    pub(super) fn middle_mouse_button(&mut self, pressed: bool) {
        if self.xr.vr_nav_edit.is_some() {
            return;
        }
        if self.menus.navigator.as_ref().is_some_and(|n| n.map_open()) {
            return;
        }
        self.input.mouse_look = pressed;
        self.input.mmb_held = pressed;
        self.sync_look_hold();
        self.sync_mouse_grab();
        self.update_hover();
    }

    /// The cursor is at (`x`, `y`), in physical pixels.
    pub(super) fn cursor_moved(&mut self, x: f32, y: f32) {
        if self.xr.vr_nav_edit.is_some() {
            return;
        }
        if let Some((hidden_x, hidden_y)) = self.input.cursor_hidden {
            if (x - hidden_x).abs() + (y - hidden_y).abs() > 8.0 {
                self.input.cursor_hidden = None;
                if let Some(win) = self.window.as_ref() {
                    win.set_cursor_visible(true);
                }
            }
        }
        // (the on-screen controls on a computer, `OMSI_TOUCH=1`: the mouse is a
        // finger on them - from #202)
        if self.input.touch.enabled {
            self.finger_move(0, glam::Vec2::new(x, y));
        }
        #[cfg(windows)]
        let vr_cockpit = self.xr.vr.is_some()
            && self.menus.game_menu.is_none()
            && matches!(self.view.as_str(), "driver" | "pax");
        #[cfg(not(windows))]
        let vr_cockpit = false;
        if vr_cockpit && !self.input.mouse_look && !self.input.mouse_drive {
            #[cfg(windows)]
            self.on_vr_cursor_moved(x, y);
        } else {
            self.on_mouse_moved(x, y);
        }
    }

    pub(super) fn left_mouse_button(&mut self, event_loop: &ActiveEventLoop, pressed: bool) {
        // while the plugins' panels have the mouse its clicks are theirs, none the bus's
        if self.integrations.plugin_focus() {
            self.plugin_click(pressed);
            return;
        }
        self.alt_tap_spoilt();
        // ... and the game's own panels' (the quick menu, the forms, the editor)
        if self.game_panel_click(pressed) {
            return;
        }
        // ... and those on a plugin's panel that takes them without the mouse (`grab`:
        // a card clicked away or kept), with the release - under the game's own
        // panels, as the plugins' panels are drawn
        if self.plugin_grab(pressed) {
            return;
        }
        if self.input.touch.enabled {
            let p = glam::Vec2::new(self.input.cursor.0, self.input.cursor.1);
            if pressed {
                self.finger_down(event_loop, 0, p);
            } else {
                self.finger_up(event_loop, 0, p, false);
            }
        } else {
            self.input.buttons_held.0 = pressed;
            // the right button already down (looking round): both held zoom, and
            // the click works nothing in the cab
            if pressed && self.input.buttons_held.1 && self.start_both_drag() {
                return;
            }
            // (the right button still held goes on zooming by itself, unless with
            // `[altView]` it turns the view)
            if !pressed
                && self.input.both_drag.is_some()
                && !(self.input.buttons_held.1 && self.right_zooms())
            {
                self.input.both_drag = None;
                self.input.mouse_look = self.input.buttons_held.1;
                self.sync_look_hold();
                self.update_hover();
            }
            self.left_button(event_loop, pressed);
        }
    }
}
