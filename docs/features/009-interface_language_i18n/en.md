# Interface language (UI translations)

> Related: [#141](https://github.com/Swttch/swttch/issues/141), [#160](https://github.com/Swttch/swttch/pull/160)

## What's new

The whole GUI can now render in your language. Settings, the chat screen, tool
cards, dialogs, the session list, notifications — everything the app draws is
translated, across **9 languages**.

A new **Settings → Appearance → Interface Language** option controls it, and it's
kept **separate from Claude's response language** (the existing "Language"
setting). Two different things:

- **Language** — the language *Claude replies in*. It's a free-text field, just
  like it is in your Claude settings file, so you can type any language.
- **Interface Language** — the language *the app's own UI* is drawn in. A dropdown
  of the languages we ship translations for.

## Supported interface languages

- English
- Türkçe (Turkish)
- Español (Spanish)
- Français (French)
- Deutsch (German)
- Português (Portuguese)
- Русский (Russian)
- فارسی (Persian)
- العربية (Arabic)

Korean, Japanese and Chinese (Simplified and Traditional) were shipped at first
and later removed. A saved choice of one of them is no longer recognized, so the
UI falls back to English instead of failing.

## What you see

In **Settings → Chat**:

- **Language** is now a text box. If you've never set it, it's empty with a
  "Türkçe" placeholder: with no value of yours, both agents are told to answer in
  Türkçe (Claude Code through the settings file the app passes with `--settings`,
  the built-in agent in its prompt), and nothing is written into `~/.claude`. If you
  had a value, it's shown as-is and is never overwritten when you update the app.

In **Settings → Appearance**:

- **Interface Language** is a new dropdown. Options are labelled in
  each language's own name (Türkçe, Deutsch, Русский, العربية, …). Pick one and the
  UI switches immediately — the sidebar/tool window, chat, dialogs, and every
  screen follow.

If you never pick an interface language, the UI is in **Türkçe** (a new install
writes `uiLanguage: "turkish"`, and an unset value means the same); pick English to
change it. It does not follow your response language.

## How it works

- Translations run on **react-i18next**. Each area of the app has its own catalog
  of strings per language; anything not yet translated falls back to English, so
  the app always works.
- The interface language is a GUI-only preference; it does **not** touch Claude's
  behavior or your `settings.json` response language. Changing one never changes
  the other.
- Adding a new language is intentionally easy for contributors — there's a guided
  `add-locale` skill in the repo that walks through creating the translation files
  and registering the language. See [`.claude/skills/add-locale/SKILL.md`](../../../.claude/skills/add-locale/SKILL.md).
