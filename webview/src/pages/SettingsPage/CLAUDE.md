# Principles for writing the settings page

Every agent that adds or modifies settings items under `SettingsPage` follows the principles below.
Exceptions are made **only in special cases or when the user gives separate instructions**.

## 1. Check first — look at the reference before anything else

**Before** adding a setting, check whether the same setting already exists in Cursor's official Claude Code extension.

- Reference location: `~/.vscode/extensions/anthropic.claude-code-*` (or `~/.cursor/extensions/...`).
  Setting keys are in `contributes.configuration` of `package.json` (e.g. `claudeCode.*`); UI text/behavior can be
  checked in `webview/index.js` (minified). (See [[cursor-claude-code-extension-bundle-reverse-engineering]])
- **If a symmetric feature exists, bring over its behavior, title/description text and value type as faithfully as possible.**
  Making it 100% identical to the reference is the best outcome and the goal. Do not make it different arbitrarily.
- Move on to the principles below only when there is no symmetric feature.

## 2. If the reference doesn't have it — simple and clear

A new setting with no counterpart in the reference should be made in the **simplest possible form**.

- Keep the description text as short as possible too. **Short enough to stay a single sentence even on mobile** — simple yet clear.
- Example: `CLAUDE_CONFIG_DIR` → label `CLAUDE_CONFIG_DIR`,
  description `Home directory for Claude's config. Same as the CLAUDE_CONFIG_DIR environment variable.`
- Avoid verbose multi-sentence descriptions (listing the scope of behavior, additional remarks, etc.).

## 3. Add new settings to General

Unless instructed otherwise, put new settings items in the [General](./General/index.tsx) section.
Place them in another section (CLI, Appearance, Privacy, etc.) only when they clearly belong to that section's domain — and even then,
take "when in doubt, General" as the default.

## 4. For naming, use the user's wording as-is

Do not arbitrarily alter labels or key names. Use the text of the words the user used **exactly as-is**.

- If the user calls it `CLAUDE_CONFIG_DIR`, the label is `CLAUDE_CONFIG_DIR` too. Do not change it on your own to ~~`Config Directory`~~.
- Expose unique identifiers such as environment variables, flags and CLI options in their original form.

## 5. Do not create a new section for a single item

Create a `SettingSection` (title + box) **only to group several related items**.
Building a whole `section + title + description + input` set just to add one input is
a UI-misuse anti-pattern. Add it as a single `SettingRow` inside an existing section.

- Good examples: [HostModeRow](./General/HostModeRow.tsx), [ClaudeConfigDirRow](./General/ClaudeConfigDirRow.tsx)
  — both are a single `SettingRow` inside the General section.
- Anti-pattern: wrapping each item in a new `<SettingSection title="...">`.

## 6. No save buttons — input is saving

Except in special cases, do not introduce a Save button. **Input = save** must hold.

- `Select` / `ToggleSwitch`: save immediately in `onChange`.
- Free input (`input`): save in `onBlur` (when focus leaves). Skip saving if the value did not change.
- Do not add ~~a separate `Save` button~~ or ~~auxiliary buttons such as "Save to global / Save to project"~~.

## Component patterns

- Split each settings item into a component in its own file (e.g. `XxxRow.tsx`) and compose them in the section's `index.tsx`.
- For common layout, use `SettingSection` / `SettingRow` from [common](./common).
- For global/local (global/project) scope, `ScopeTabs` synchronizes the scope of both `useSettings` and `useClaudeSettings`,
  so an item reads the `scope` of either one and saves according to the current tab.
- Style only with Tailwind classes. Inline `style={{}}` is forbidden.
- For props declarations, named exports, splitting into a folder beyond 100 lines, etc., follow the project root conventions.

## Save-on-blur example (ClaudeConfigDirRow)

```tsx
<SettingRow label="CLAUDE_CONFIG_DIR" description="...">
  <input
    value={draft}
    onChange={(e) => setDraft(e.target.value)}
    onBlur={() => void commit()}   // input = save, no separate button
    placeholder="Default (~/.claude)"
  />
</SettingRow>
```
