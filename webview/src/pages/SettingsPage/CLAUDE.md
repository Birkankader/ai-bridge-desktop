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
  A panel's description is held to two short sentences, and a list inside a panel shows at most two lines of each
  item's own description (`line-clamp-2`, the whole text in `title`). A form that adds an item stays folded behind its
  button until asked for (the Hooks panel's **Add a hook**).
- Example: `CLAUDE_CONFIG_DIR` → label `CLAUDE_CONFIG_DIR`,
  description `Home directory for Claude's config. Same as the CLAUDE_CONFIG_DIR environment variable.`
- Avoid verbose multi-sentence descriptions (listing the scope of behavior, additional remarks, etc.).

## 3. Put a new setting where a user would look for it

Settings are split into pages of one subject each, listed in [catalog.tsx](./catalog.tsx) under two headings of
the navigation (`section`): **Agent** (Agents & models, Tools, Chat, Permissions, Commands & skills, Memory, Plugins &
hooks, MCP servers) and **App** (Keyboard shortcuts, Appearance, Editor & diff, Integrations, Usage, Devices & system,
About & diagnostics). There is no catch-all page, and a page that grows into a wall of boxes is split by subject
(as Behaviour & permissions was) rather than folded behind sections.

- A row only an expert changes (request headers, a working budget, the colour of one element) is marked
  `advanced: true` with `group: 'groups.advanced'`: it stays on its page, folded with the page's (or the agent's)
  other such rows in one **Advanced** box under every other box ([SettingFold](./common/SettingFold.tsx)), and search
  still finds it and opens the box. An expert row is folded, never removed. Only rows are folded, never a panel and
  nothing on Permissions, and a page or an agent folds two rows or none. What a new install must set stays in sight.

- Pick the page a user would open first when looking for the setting. Ask "what does this change?":
  what one agent connects to or runs from → Agents & models, with `agent` on its entry (the models a profile uses
  beside its main one go in Helper models, not in the connection box); what the built-in agent's own tools reach or
  run after an edit (web search, the formatter) → Tools; how a conversation behaves or tells you it is done → Chat;
  what any agent may do without asking and the tools it may use → Permissions; what the user adds to every agent from
  their data folder (commands, skills, agents, team templates) → Commands & skills; what the agent remembers → Memory;
  installed bundles and hooks → Plugins & hooks; how a file or diff opens → Editor & diff; what the screen looks like
  → Appearance; what the built-in agent spent or is doing → Usage; this computer while the app runs, other devices
  and the console command → Devices & system; the app's own version and the rare switches most users never touch →
  About & diagnostics.
- A new page needs its `Route` (in the order of the catalog), a `section`, a `nav.<id>` label in every locale and a row in the
  command palette's list (`ShellPalette.tsx`, kept by hand because Settings loads on demand; a test compares it with
  the catalog). A retired page's route stays in `SETTINGS_REDIRECTS`, since a restored window can still name it.
- Mark a row `scoped: true` when it saves per project. The page's `scoped` flag follows from its rows (a test
  keeps them equal), and only those pages show the All projects / This project tabs.
- Add the row component in a category folder **and** an entry for it in `SETTINGS_ENTRIES` in `catalog.tsx`.
  The page and the search both render from that list, so a row with no entry is neither shown nor found.
  `catalog.test.ts` fails when a `*Row.tsx` is missing from the catalog.
- An entry with `agent` is on the page only while that agent is chosen in the page's agent switch
  ([AgentTabs](./AgentTabs.tsx)); search reaches it whichever agent is on screen, and opening a result switches to it.
  A setting that applies to every agent has no `agent` and belongs on Chat or Permissions, not above the switch.
- Give the entry `keywords` for the words a user might type instead of the label, in English and Turkish, plus the
  setting key (e.g. `'ram cpu bellek memory performance lowResourceMode'`). Label, description, box title and
  category name are already searched in the current language and in English.

## 4. For naming, use the user's wording as-is

Do not arbitrarily alter labels or key names. Use the text of the words the user used **exactly as-is**.

- If the user calls it `CLAUDE_CONFIG_DIR`, the label is `CLAUDE_CONFIG_DIR` too. Do not change it on your own to ~~`Config Directory`~~.
- Expose unique identifiers such as environment variables, flags and CLI options in their original form.

## 5. Do not create a new section for a single item

A titled box groups **several related items**. Building a whole `section + title + description + input` set
just to add one input is a UI-misuse anti-pattern. Add it as a single `SettingRow`.

- Rows get their box from the catalog: consecutive entries with the same `group` share one titled box
  (e.g. Editor's Diff View); entries without a group share an untitled one.
  Give a `group` only when it would hold two or more rows.
- Good examples: [UiDirectionRow](./Appearance/UiDirectionRow.tsx), [ClaudeConfigDirRow](./ClaudeCode/ClaudeConfigDirRow.tsx)
  — each is a single `SettingRow` and one catalog entry.
- Anti-pattern: wrapping a row in its own `<SettingSection title="...">`.

## 6. No save buttons — input is saving

Except in special cases, do not introduce a Save button. **Input = save** must hold.

- `Select` / `ToggleSwitch`: save immediately in `onChange`.
- Free input (`input`): save in `onBlur` (when focus leaves). Skip saving if the value did not change.
- Do not add ~~a separate `Save` button~~ or ~~auxiliary buttons such as "Save to global / Save to project"~~.
- Exception: a form that adds a new item needing two or more fields at once (the Hooks panel, the Memory panel's
  "Add an entry") has an explicit Add and Cancel. Saving on blur would fire on Cancel and when moving from one
  field to the next. Editing an item that already exists still saves on blur.

## Component patterns

- Split each settings item into a component in its own file (e.g. `XxxRow.tsx`) and list it in `catalog.tsx`.
  There is no per-category `index.tsx`: [CategoryPage](./CategoryPage.tsx) lays out a category's entries and
  [SearchResults](./SearchResults.tsx) shows matching ones, so a row must render on its own, outside any section.
- A row renders a `SettingRow` (`kind: 'row'`). Something larger that cannot be one row, such as the MCP server list,
  is a `kind: 'panel'` entry: it gets its own box on the page and an Open button in search results.
- For common layout, use `SettingSection` / `SettingRow` from [common](./common). `SettingRow` keeps the control beside
  the label and wraps it below only when the two do not fit, so do not add width breakpoints to a row.
- A list inside a panel is built from [SettingDetails](./common/SettingDetails.tsx), as the Plugins and Hooks panels
  are: `SettingListGroup` for each titled part (the app's own, the user's), an item's facts as `DetailList` / `Detail`
  (label and value, the same label width in every item, never a run of `Label: value` lines), names as `NameChips`, a
  state as a `StatusChip` beside the name, and what needs the reader first as an `ItemNotice` under the description.
- For global/local (global/project) scope, `ScopeTabs` synchronizes the scope of both `useSettings` and `useClaudeSettings`,
  so an item reads the `scope` of either one and saves according to the current tab. The tabs show only on categories
  marked `scoped` in the catalog; mark a category `scoped` when any of its rows saves per project.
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
