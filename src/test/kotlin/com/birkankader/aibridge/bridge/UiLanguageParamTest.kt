package com.birkankader.aibridge.bridge

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

/**
 * Unit tests for [parseUiLanguageParam] — the param parsing used by the
 * UI_LANGUAGE_CHANGED notification handler. The Node backend pushes
 * `{ "uiLanguage": "turkish" | ... | null }`; this extracts the raw stored value so
 * [com.birkankader.aibridge.toolwindow.realization.StartupText] can cache it.
 */
class UiLanguageParamTest {

    private fun params(jsonText: String) =
        Json.parseToJsonElement(jsonText).jsonObject

    @Test
    fun `extracts the uiLanguage string`() {
        assertEquals("turkish", parseUiLanguageParam(params("""{"uiLanguage":"turkish"}""")))
    }

    @Test
    fun `returns null for a cleared, missing or non-string value`() {
        assertNull(parseUiLanguageParam(params("""{"uiLanguage":null}""")))
        assertNull(parseUiLanguageParam(params("{}")))
        assertNull(parseUiLanguageParam(params("""{"uiLanguage":1}""")))
    }
}
