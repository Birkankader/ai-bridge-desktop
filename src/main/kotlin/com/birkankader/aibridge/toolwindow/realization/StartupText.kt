package com.birkankader.aibridge.toolwindow.realization

import com.intellij.ide.util.PropertiesComponent
import java.util.Locale
import java.util.ResourceBundle

/**
 * Loading and startup-error text in the user's chosen interface language.
 *
 * The panel draws this before any chat page exists, so it cannot ask the page which
 * language the user picked. The backend owns the `uiLanguage` setting and pushes the
 * global value over RPC (UI_LANGUAGE_CHANGED, on connect and on a global save); it is
 * cached in [PropertiesComponent] and used from the next panel on. Until a push has
 * ever arrived the text is English, the same default the chat UI uses.
 *
 * Strings live in `messages/StartupBundle*.properties`. Bundles are looked up without
 * the JVM's default-locale fallback: a Turkish OS must not turn an English user's
 * startup text Turkish. Kept free of Swing so it can be tested directly.
 */
internal object StartupText {

    private const val KEY = "com.birkankader.aibridge.uiLanguage"
    private const val BUNDLE = "messages.StartupBundle"
    const val DEFAULT_LOCALE = "en"

    /** A verbatim copy of LANGUAGE_TO_LOCALE in webview/src/i18n/languageMap.ts. */
    val LANGUAGE_TO_LOCALE: Map<String, String> = mapOf(
        "english" to "en",
        "turkish" to "tr",
        "spanish" to "es",
        "french" to "fr",
        "german" to "de",
        "portuguese" to "pt",
        "russian" to "ru",
        "persian" to "fa",
        "arabic" to "ar",
    )

    private val noFallback = ResourceBundle.Control.getNoFallbackControl(ResourceBundle.Control.FORMAT_PROPERTIES)

    /** Minimal persistence backend, so the lookup can be tested without the IDE. */
    interface Store {
        fun read(): String?
        fun write(raw: String?)
    }

    private object PropertiesComponentStore : Store {
        override fun read(): String? = PropertiesComponent.getInstance().getValue(KEY)
        override fun write(raw: String?) = PropertiesComponent.getInstance().setValue(KEY, raw)
    }

    /** Cache the stored `uiLanguage` value the backend pushed; null means the default. */
    fun update(raw: String?, store: Store = PropertiesComponentStore) = store.write(raw)

    /** The UI locale for the cached language. Unknown or missing values are English. */
    fun locale(store: Store = PropertiesComponentStore): String = LANGUAGE_TO_LOCALE[store.read()] ?: DEFAULT_LOCALE

    fun bundle(locale: String): ResourceBundle =
        ResourceBundle.getBundle(BUNDLE, Locale.forLanguageTag(locale), StartupText::class.java.classLoader, noFallback)

    fun get(key: String, locale: String = locale()): String = bundle(locale).getString(key)

    /**
     * The loading label for [phase]: what is being prepared, then the current step in
     * smaller [detailColor] type. [LoadingPhase.LOADING_PAGE] stays one plain line,
     * because the page's own placeholder takes over with that same text and a change
     * of shape there would make it jump.
     */
    fun loading(phase: LoadingPhase, detailColor: String, locale: String = locale()): String {
        val bundle = bundle(locale)
        if (phase == LoadingPhase.LOADING_PAGE) return bundle.getString(phase.textKey)
        return "<html><div style='text-align:center;'>${escapeHtml(bundle.getString("loading.title"))}<br>" +
            "<span style='font-size:90%;color:#$detailColor;'>${escapeHtml(bundle.getString(phase.textKey))}</span></div></html>"
    }

    fun escapeHtml(s: String): String = s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
}
