package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNotEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.util.Locale

class StartupTextTest {

    private class MemoryStore(var value: String? = null) : StartupText.Store {
        override fun read(): String? = value
        override fun write(raw: String?) { value = raw }
    }

    private val locales = StartupText.LANGUAGE_TO_LOCALE.values.toList()
    private val baseKeys = StartupText.bundle(StartupText.DEFAULT_LOCALE).keySet()

    @Test
    fun `every locale bundle has exactly the English keys`() {
        for (locale in locales) {
            assertEquals(baseKeys, StartupText.bundle(locale).keySet(), locale)
        }
    }

    @Test
    fun `every locale except English has its own text`() {
        for (locale in locales - StartupText.DEFAULT_LOCALE) {
            for (key in listOf("loading.page", "error.title", "error.retry")) {
                assertNotEquals(StartupText.get(key, "en"), StartupText.get(key, locale), "$locale $key")
            }
        }
    }

    @Test
    fun `English does not follow the JVM default locale`() {
        val saved = Locale.getDefault()
        try {
            Locale.setDefault(Locale.forLanguageTag("tr"))
            assertEquals("Loading chat...", StartupText.get("loading.page", "en"))
        } finally {
            Locale.setDefault(saved)
        }
    }

    @Test
    fun `cached language maps to its locale, and anything else to English`() {
        val store = MemoryStore()
        assertEquals("en", StartupText.locale(store))

        StartupText.update("turkish", store)
        assertEquals("tr", StartupText.locale(store))

        StartupText.update("korean", store)
        assertEquals("en", StartupText.locale(store))

        StartupText.update(null, store)
        assertEquals("en", StartupText.locale(store))
    }

    @Test
    fun `English phase text is the log message`() {
        for (phase in LoadingPhase.values()) {
            assertEquals(phase.message, StartupText.get(phase.textKey, "en"), phase.name)
        }
    }

    @Test
    fun `page loading text is one plain line`() {
        assertEquals("Sohbet yükleniyor...", StartupText.loading(LoadingPhase.LOADING_PAGE, "888888", "tr"))
    }

    @Test
    fun `backend phases show the title and the step in the detail color`() {
        val html = StartupText.loading(LoadingPhase.LOCATING_NODE, "888888", "de")

        assertTrue(html.startsWith("<html>"), html)
        assertTrue(html.contains("Chat wird vorbereitet..."), html)
        assertTrue(html.contains("color:#888888;'>Node.js wird gesucht...</span>"), html)
    }

    @Test
    fun `escapeHtml escapes markup characters`() {
        assertEquals("a &lt;b&gt; &amp; c", StartupText.escapeHtml("a <b> & c"))
        assertFalse(StartupText.escapeHtml("<").contains("<"))
    }

    @Test
    fun `the page placeholder has the same text for every locale`() {
        // The IDE label hands over to the page's own placeholder; a different string
        // there would make the text change the moment the page shows.
        val indexHtml = File("webview/index.html").readText()

        assertTrue(indexHtml.contains(">${StartupText.get("loading.page", "en")}</div>"))
        for (locale in locales - StartupText.DEFAULT_LOCALE) {
            assertTrue(
                indexHtml.contains("$locale: '${StartupText.get("loading.page", locale)}'"),
                "webview/index.html has no matching boot text for $locale",
            )
        }
    }
}
