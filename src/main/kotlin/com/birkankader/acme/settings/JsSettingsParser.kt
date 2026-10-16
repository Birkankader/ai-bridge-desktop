package com.birkankader.acme.settings

import kotlinx.serialization.json.*

/**
 * Utility that parses and generates settings files in JS `export default { ... }` format.
 *
 * Parsing pipeline:
 * 1. stripComments() - remove comments (state-machine based, preserves string literals)
 * 2. unwrapExportDefault() - remove the export default prefix / trailing ;
 * 3. removeTrailingCommas() - remove JSON-incompatible trailing commas
 * 4. quoteUnquotedKeys() - add quotes to unquoted keys (belt-and-suspenders)
 * 5. Parse with kotlinx.serialization.json (isLenient)
 */
object JsSettingsParser {

    private val lenientJson = Json {
        isLenient = true
        ignoreUnknownKeys = true
    }

    /**
     * Parses JS settings file content into a Map<String, JsonElement>
     * @param jsContent full content of the settings.js file
     * @return parsed settings map
     * @throws IllegalArgumentException if parsing fails
     */
    fun parse(jsContent: String): Map<String, JsonElement> {
        val stripped = stripComments(jsContent)
        val unwrapped = unwrapExportDefault(stripped)
        val noTrailing = removeTrailingCommas(unwrapped)
        val quoted = quoteUnquotedKeys(noTrailing)
        return lenientJson.parseToJsonElement(quoted).jsonObject.toMap()
    }

    /**
     * Generates a JS string in export default { ... } format from a settings map
     * @param settings settings map (LinkedHashMap recommended to preserve order)
     * @param comments map of comments for each key
     * @return settings.js file content
     */
    fun generate(settings: Map<String, JsonElement>, comments: Map<String, String>): String {
        val sb = StringBuilder()
        sb.appendLine("// ~/.claude-code-for-acme/settings.js")
        sb.appendLine("// AI Bridge - User settings")
        sb.appendLine("export default {")

        val entries = settings.entries.toList()
        for ((index, entry) in entries.withIndex()) {
            val comment = comments[entry.key]
            if (comment != null) {
                if (index > 0) sb.appendLine()  // blank line separator
                sb.appendLine("  // $comment")
            }
            val comma = if (index < entries.size - 1) "," else ""
            val valueStr = when (val v = entry.value) {
                is JsonNull -> "null"
                is JsonPrimitive -> if (v.isString) "\"${escapeStringValue(v.content)}\"" else v.content
                else -> v.toString()
            }
            sb.appendLine("  ${entry.key}: $valueStr$comma")
        }

        sb.appendLine("}")
        return sb.toString()
    }

    /**
     * Removes comments from JS content.
     * State-machine based; the inside of string literals is preserved.
     *
     * States: NORMAL, IN_STRING_DOUBLE, IN_STRING_SINGLE, IN_LINE_COMMENT, IN_BLOCK_COMMENT
     */
    internal fun stripComments(input: String): String {
        val sb = StringBuilder()
        var i = 0
        var state = State.NORMAL

        while (i < input.length) {
            when (state) {
                State.NORMAL -> {
                    when {
                        // Start of a line comment
                        i + 1 < input.length && input[i] == '/' && input[i + 1] == '/' -> {
                            state = State.IN_LINE_COMMENT
                            i += 2
                        }
                        // Start of a block comment
                        i + 1 < input.length && input[i] == '/' && input[i + 1] == '*' -> {
                            state = State.IN_BLOCK_COMMENT
                            i += 2
                        }
                        // Start of a double-quoted string
                        input[i] == '"' -> {
                            state = State.IN_STRING_DOUBLE
                            sb.append(input[i])
                            i++
                        }
                        // Start of a single-quoted string
                        input[i] == '\'' -> {
                            state = State.IN_STRING_SINGLE
                            sb.append(input[i])
                            i++
                        }
                        else -> {
                            sb.append(input[i])
                            i++
                        }
                    }
                }
                State.IN_STRING_DOUBLE -> {
                    if (input[i] == '\\' && i + 1 < input.length) {
                        // Preserve escape sequences
                        sb.append(input[i])
                        sb.append(input[i + 1])
                        i += 2
                    } else if (input[i] == '"') {
                        state = State.NORMAL
                        sb.append(input[i])
                        i++
                    } else {
                        sb.append(input[i])
                        i++
                    }
                }
                State.IN_STRING_SINGLE -> {
                    if (input[i] == '\\' && i + 1 < input.length) {
                        sb.append(input[i])
                        sb.append(input[i + 1])
                        i += 2
                    } else if (input[i] == '\'') {
                        state = State.NORMAL
                        sb.append(input[i])
                        i++
                    } else {
                        sb.append(input[i])
                        i++
                    }
                }
                State.IN_LINE_COMMENT -> {
                    if (input[i] == '\n') {
                        state = State.NORMAL
                        sb.append('\n')  // keep the newline
                    }
                    i++
                }
                State.IN_BLOCK_COMMENT -> {
                    if (i + 1 < input.length && input[i] == '*' && input[i + 1] == '/') {
                        state = State.NORMAL
                        i += 2
                    } else {
                        i++
                    }
                }
            }
        }

        return sb.toString()
    }

    /**
     * Removes the export default prefix and the trailing semicolon
     */
    internal fun unwrapExportDefault(input: String): String {
        var s = input.trim()
        // Remove the export default prefix
        s = s.replace(Regex("""^\s*export\s+default\s*"""), "")
        // Remove the trailing semicolon
        s = s.trimEnd().removeSuffix(";").trimEnd()
        return s
    }

    /**
     * Removes trailing commas (for JSON compatibility)
     *
     * Limitation: this regex can also match commas inside string literals.
     * In the current use case (settings.js) there are no free-text entries, so this
     * limitation does not matter. If free-text settings are added in the future,
     * this must be replaced with a string-aware parser.
     */
    internal fun removeTrailingCommas(input: String): String {
        // NOTE: this regex does not distinguish the inside of string literals.
        // All settings.js values are restricted enums/numbers/booleans, so it is safe for now.
        // If free-text settings are added, replace this with a string-aware parser.
        return input.replace(Regex(",(\\s*[}\\]])"), "$1")
    }

    /**
     * Adds quotes to unquoted keys (belt-and-suspenders)
     * isLenient=true already supports unquoted keys, but this pre-processing is a safety net.
     *
     * Limitation: only flat, single-level objects are supported.
     * With nested objects, inner keys could be matched incorrectly, so
     * this function must be replaced if nested settings are added.
     */
    internal fun quoteUnquotedKeys(input: String): String {
        return input.replace(Regex("""(?<=\{|,)\s*(\w+)\s*:""")) { match ->
            val key = match.groupValues[1]
            match.value.replace(key, "\"$key\"")
        }
    }

    /**
     * Escapes special characters in a string value
     * - backslash -> \\
     * - double quote -> \"
     * - newline -> \n
     * - tab -> \t
     */
    private fun escapeStringValue(value: String): String {
        return value
            .replace("\\", "\\\\")
            .replace("\"", "\\\"")
            .replace("\n", "\\n")
            .replace("\t", "\\t")
    }

    private enum class State {
        NORMAL,
        IN_STRING_DOUBLE,
        IN_STRING_SINGLE,
        IN_LINE_COMMENT,
        IN_BLOCK_COMMENT
    }
}
