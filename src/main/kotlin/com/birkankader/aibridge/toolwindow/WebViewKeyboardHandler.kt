package com.birkankader.aibridge.toolwindow

import org.cef.browser.CefBrowser
import org.cef.handler.CefKeyboardHandler
import org.cef.handler.CefKeyboardHandlerAdapter
import org.cef.misc.BoolRef
import org.cef.misc.EventFlags
import java.awt.event.KeyEvent

/**
 * WebView keyboard handler
 *
 * Sets is_keyboard_shortcut to false so that certain key combinations are not
 * intercepted by the IDE and the key events are delivered to the WebView.
 *
 * Handled shortcuts:
 * - macOS: Cmd+Arrow, Option+Arrow (text navigation)
 * - macOS: Cmd+, (open settings - prevents the IntelliJ Settings dialog)
 * - Windows/Linux: Ctrl+, (open settings)
 *
 * No key is assigned to DevTools. F12 used to open it, but the CEF key handler bypasses
 * the IntelliJ action system, so the chat swallowed the IDE's F12 shortcuts wholesale
 * (WebStorm's Alt+F12 = Terminal tool window) and users had no way to turn it off (issue #333).
 * It is now opened only via the "Open DevTools" button on the settings screen.
 */
class WebViewKeyboardHandler : CefKeyboardHandlerAdapter() {

    companion object {
        // Arrow key codes (using AWT KeyEvent constants - same as Windows VK codes)
        private val ARROW_KEYS = setOf(
            KeyEvent.VK_LEFT,   // 37
            KeyEvent.VK_RIGHT,  // 39
            KeyEvent.VK_UP,     // 38
            KeyEvent.VK_DOWN    // 40
        )

        // Comma key code (Windows VK_OEM_COMMA = 0xBC = 188)
        // Caution: differs from AWT KeyEvent.VK_COMMA (44). CEF uses Windows VK codes.
        private const val VK_OEM_COMMA = 188
    }

    override fun onPreKeyEvent(
        browser: CefBrowser?,
        event: CefKeyboardHandler.CefKeyEvent?,
        is_keyboard_shortcut: BoolRef?
    ): Boolean {
        if (event == null || is_keyboard_shortcut == null) {
            return false
        }

        val keyCode = event.windows_key_code
        val modifiers = event.modifiers

        val isMetaDown = (modifiers and EventFlags.EVENTFLAG_COMMAND_DOWN) != 0
        val isAltDown = (modifiers and EventFlags.EVENTFLAG_ALT_DOWN) != 0
        val isCtrlDown = (modifiers and EventFlags.EVENTFLAG_CONTROL_DOWN) != 0
        val isArrowKey = keyCode in ARROW_KEYS

        // macOS: Cmd+Arrow, Option+Arrow (text navigation)
        if (isArrowKey && (isMetaDown || isAltDown)) {
            is_keyboard_shortcut.set(false)
        }

        // Cmd+, (macOS) or Ctrl+, (Windows/Linux) - open settings
        // Delivered to the WebView so IntelliJ's ShowSettings action does not intercept it
        if (keyCode == VK_OEM_COMMA && (isMetaDown || isCtrlDown)) {
            is_keyboard_shortcut.set(false)
        }

        // Return false to allow normal processing
        return false
    }
}
