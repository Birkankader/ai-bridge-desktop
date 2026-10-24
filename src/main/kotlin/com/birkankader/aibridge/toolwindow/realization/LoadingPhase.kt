package com.birkankader.aibridge.toolwindow.realization

/**
 * The sequential phases shown in the panel's placeholder label while the chat page is
 * not yet on screen. [message] is the English text, used in logs; the label shows the
 * [textKey] entry of [StartupText] in the user's interface language.
 */
enum class LoadingPhase(val message: String, val textKey: String) {
    BACKEND_START("Starting backend...", "loading.backendStart"),
    // Fine-grained backend-start sub-phases, emitted from NodeProcessManager.start()
    // so the placeholder reflects real progress instead of a single frozen line while
    // node discovery / shell-PATH capture / resource extraction run (issue #97).
    LOCATING_NODE("Locating Node.js...", "loading.locatingNode"),
    PREPARING_BACKEND("Preparing backend files...", "loading.preparingBackend"),
    WAITING_FOR_PORT("Waiting for backend to be ready...", "loading.waitingForPort"),
    // The backend is up and the page is loading; kept over the browser until it draws.
    LOADING_PAGE("Loading chat...", "loading.page"),
}
