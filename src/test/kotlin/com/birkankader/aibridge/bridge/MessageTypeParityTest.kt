package com.birkankader.aibridge.bridge

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.lang.reflect.Modifier

/**
 * Keeps the Kotlin [MessageType] object equal to the TS `MessageType` enum.
 *
 * The enum is the single source of truth for every IPC message type. Kotlin keeps
 * its own copy only because the JVM cannot import it, so nothing but this test stops
 * the two from drifting: a member added on one side, a value changed, or a plain
 * string literal creeping back into the Kotlin sources.
 *
 * Reads the TS files relative to the project directory, the way PageCoverTest
 * reads `webview/index.html`; Gradle runs tests in the project directory, and
 * `build.gradle.kts` declares both files as test inputs so an edit to either one
 * reruns this test instead of reusing an up-to-date result.
 */
class MessageTypeParityTest {

    private val webviewEnum = File("webview/src/shared/message-type.ts")
    private val backendEnum = File("backend/src/shared/message-type.ts")

    // A block or a line comment, whichever starts first in the text.
    private val comment = Regex("""/\*[\s\S]*?\*/|//[^\n]*""")
    private val member = Regex("""([A-Z][A-Z0-9_]*)\s*=\s*'([^']*)'""")

    /** Name to value for every member of the TS enum, in declaration order. */
    private fun tsMembers(file: File): List<Pair<String, String>> {
        assertTrue(file.isFile, "${file.path} is where the test expects it")
        val source = file.readText()
        val start = source.indexOf("export enum MessageType {")
        assertTrue(start >= 0, "${file.path} declares `export enum MessageType {`")
        val end = source.indexOf("\n}", start)
        assertTrue(end > start, "${file.path}: the MessageType enum is closed by a `}` on its own line")
        val body = source.substring(start, end).replace(comment, "")
        val members = member.findAll(body).map { it.groupValues[1] to it.groupValues[2] }.toList()
        // A parser that silently finds nothing would pass every comparison below. The floor
        // sits well under the real count, so removing members that are no longer sent does not trip it.
        assertTrue(members.size >= 100,"${file.path}: parsed only ${members.size} members, the parser is broken")
        return members
    }

    /** Name to value for every `const val` of the Kotlin object. */
    private fun kotlinMembers(): Map<String, String> =
        MessageType::class.java.declaredFields
            .filter { Modifier.isStatic(it.modifiers) && it.type == String::class.java }
            .associate { it.name to it.get(null) as String }

    @Test
    fun `the webview and backend copies of the enum are byte-identical`() {
        assertTrue(webviewEnum.isFile && backendEnum.isFile, "both message-type.ts files exist")
        assertTrue(
            webviewEnum.readBytes().contentEquals(backendEnum.readBytes()),
            "webview/src/shared/message-type.ts and backend/src/shared/message-type.ts differ; " +
                "edit the webview copy and copy it over the backend one (see shared/CLAUDE.md)",
        )
    }

    @Test
    fun `every TS member has its own name as its value and none is duplicated`() {
        val members = tsMembers(webviewEnum)

        val renamed = members.filter { (name, value) -> name != value }
        assertTrue(renamed.isEmpty(), "TS members whose value differs from their name: $renamed")

        val names = members.map { it.first }
        val repeatedNames = names.groupBy { it }.filterValues { it.size > 1 }.keys
        assertTrue(repeatedNames.isEmpty(), "TS members declared more than once: $repeatedNames")

        val repeatedValues = members.map { it.second }.groupBy { it }.filterValues { it.size > 1 }.keys
        assertTrue(repeatedValues.isEmpty(), "TS members sharing a value: $repeatedValues")
    }

    @Test
    fun `Kotlin MessageType has exactly the members of the TS enum`() {
        val ts = tsMembers(webviewEnum).toMap()
        val kotlin = kotlinMembers()

        val missing = (ts.keys - kotlin.keys).sorted()
        val extra = (kotlin.keys - ts.keys).sorted()
        assertTrue(
            missing.isEmpty() && extra.isEmpty(),
            "Kotlin MessageType drifted from the TS enum. " +
                "Missing in Kotlin (add a `const val`): $missing. " +
                "Only in Kotlin (remove it, or add it to the TS enum): $extra",
        )

        val wrongValues = ts.keys.filter { kotlin[it] != ts[it] }
            .map { "$it: TS '${ts[it]}' vs Kotlin '${kotlin[it]}'" }
        assertTrue(wrongValues.isEmpty(), "Kotlin MessageType values differ from the TS enum: $wrongValues")

        // Value = name is the whole point of the mirror; say so explicitly rather
        // than leave it implied by the TS-side check.
        val renamed = kotlin.filter { (name, value) -> name != value }
        assertTrue(renamed.isEmpty(), "Kotlin MessageType members whose value differs from their name: $renamed")
    }

    @Test
    fun `deleted IPC types stay deleted`() {
        val names = tsMembers(webviewEnum).map { it.first }.toSet()
        val kotlin = kotlinMembers().keys

        val removed = listOf("UPDATE_PLUGIN", "GET_PLUGIN_UPDATES", "APPLY_DIFF", "REJECT_DIFF", "FOLDER_SELECTED", "LOG_LINE", "GET_ACCOUNT")
        assertEquals(emptyList<String>(), removed.filter { it in names }, "removed types are back in the TS enum")
        assertEquals(emptyList<String>(), removed.filter { it in kotlin }, "removed types are back in Kotlin MessageType")

        val added = listOf("NATIVE_DROP", "CLI_ACCOUNT_CHANGED")
        assertEquals(emptyList<String>(), added.filter { it !in names }, "added types are missing from the TS enum")
        assertEquals(emptyList<String>(), added.filter { it !in kotlin }, "added types are missing from Kotlin MessageType")
    }

    @Test
    fun `Kotlin sources name IPC types through MessageType`() {
        val names = tsMembers(webviewEnum).map { it.first }.toSet()
        val literal = Regex(""""([A-Z][A-Z0-9_]{2,})"""")
        val sources = File("src/main/kotlin")
        assertTrue(sources.isDirectory, "src/main/kotlin is where the test expects it")

        val offenders = sources.walkTopDown()
            .filter { it.isFile && it.extension == "kt" && it.name != "MessageType.kt" }
            .flatMap { file ->
                file.readLines().withIndex().flatMap { (index, line) ->
                    literal.findAll(line)
                        .filter { it.groupValues[1] in names }
                        .map { "${file.relativeTo(sources).path.replace('\\', '/')}:${index + 1} ${it.value}" }
                        .toList()
                }
            }
            .toList()

        assertTrue(
            offenders.isEmpty(),
            "Use the MessageType constant instead of a string literal for an IPC type: $offenders",
        )
    }
}
