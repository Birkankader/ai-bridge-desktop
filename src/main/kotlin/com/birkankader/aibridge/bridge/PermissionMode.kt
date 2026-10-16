package com.birkankader.aibridge.bridge

/**
 * Maps WebView InputMode values to Claude CLI --permission-mode flag values.
 *
 * The inputMode string received from the WebView (JSON raw string) is converted defensively via fromInputMode().
 */
enum class PermissionMode(val inputMode: String, val cliFlag: String) {
    PLAN("plan", "plan"),
    BYPASS("bypass", "bypassPermissions"),
    ASK_BEFORE_EDIT("ask_before_edit", "default"),
    AUTO_EDIT("auto_edit", "acceptEdits");

    companion object {
        private val INPUT_MODE_MAP = values().associateBy { it.inputMode }

        /**
         * Finds the PermissionMode for an inputMode string received from the WebView.
         * Returns null for an unknown value so the --permission-mode flag is omitted.
         */
        fun fromInputMode(inputMode: String?): PermissionMode? {
            if (inputMode == null) return null
            return INPUT_MODE_MAP[inputMode]
        }
    }
}
