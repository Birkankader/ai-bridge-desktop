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
  description `Where Claude Code keeps its settings, login and chats. Same as the CLAUDE_CONFIG_DIR environment variable.`
  An identifier says nothing to most people, so its description says in plain words what the setting is for.
- Avoid verbose multi-sentence descriptions (listing the scope of behavior, additional remarks, etc.).

## 3. Put a new setting where a user would look for it

Settings are split into pages of one subject each, listed in [categories.ts](./categories.ts) under two headings of
the navigation (`section`): **Agent** (Agents & models, Permissions, Chat & notifications, Tools & MCP servers, Commands &
skills, Plugins & hooks, Memory, Usage) and **App** (Appearance, Keyboard shortcuts, Voice control, Jira, Bitbucket &
Office, Computer & remote access, Updates & about). There is no catch-all page. The names and the places come from
readers who saw only the names and said where they would click: when you move or rename something, ask that question
again instead of arguing from the code.

**Settings do not grow for free.** They have been cleaned out several times and filled up again one reasonable row at a
time. Before adding one, in this order: can a good default make it unnecessary; can an existing row take one more choice;
is it for an expert, so `advanced`; only then a row in sight. [budget.test.ts](./__tests__/budget.test.ts) holds the number
of pages and of rows in sight on each: when it fails, fold, merge or drop a setting; do not raise the number for a new row.

- A row only an expert changes (request headers, a working budget, the colour of one element) is marked
  `advanced: true` with `group: 'groups.advanced'`: it stays on its page, folded with the page's (or the agent's)
  other such rows in one **Advanced** box under every other box ([SettingFold](./common/SettingFold.tsx)), and search
  still finds it and opens the box. An expert row is folded, never removed. Only rows are folded, never a panel and
  nothing on Permissions, and a page or an agent folds two rows or none. What a new install must set stays in sight.
  One panel folds inside its own box: About's Privacy keeps its promise (no telemetry) in sight and the long list of
  what goes where closed, because it is text read once, not a setting.

- Pick the page a user would open first when looking for the setting, from the names in the navigation alone. Ask "what
  does this change?": what one agent connects to or runs from → Agents & models, with `agent` on its entry (the models a
  profile uses beside its main one go in Helper models, not in the connection box; what only Claude's CLI reads, its
  terminal and its checkpoints included, on Claude's tab); what any agent may do without asking, and what a question
  shows → Permissions; how a conversation behaves, what it looks like and how it tells you it is done → Chat &
  notifications; what the agent can use beside the project's files (MCP servers, the web, the browser, the formatter) →
  Tools & MCP servers; what the user adds to every agent from their data folder (commands, skills, agents, team templates)
  → Commands & skills; installed bundles and hooks → Plugins & hooks; what the agent remembers → Memory; what the built-in
  agent spent or is doing → Usage; what the whole app looks like → Appearance; the servers of a team → Jira, Bitbucket &
  Office; this computer while the app runs, what opens a file, the agent at its screen (computer use), other devices, the
  console command and what the app left on the disk → Computer & remote access; the app's own version and the rare switches
  most users never touch → Updates & about.
- When people look for it on another page as well, name that page in the entry's `soughtOn`: the page gets a link to it at
  its foot ([RelatedSettings](./common/RelatedSettings.tsx)), at most four a page. A setting is drawn in one place only.
- A row that changes nothing until another switch is on names that switch in `shownWhile`: its page draws it only then, and
  search always finds it.
- A new page needs its `Route` (in the order of `categories.ts`), a `section` and a `nav.<id>` label in every locale; the
  command palette lists it from there. A retired page's route stays in `SETTINGS_REDIRECTS`, since a restored window can
  still name it, with the setting it was about in `SETTINGS_REDIRECT_SETTING` when that is not the first of the new page.
  A renamed page keeps its old name in `formerNames`, so the search and the palette still find it by that.
  A link to a setting (`openSettingsAt(route, { settingId })`) names the page it is on; a test reads every one of them.
- Mark a row `scoped: true` when it saves per project. The page's `scoped` flag follows from its rows (a test
  keeps them equal), and only those pages show the All projects / This project tabs. **This project** shows only the rows
  a project can set for itself, with one line that leads back to the rest. There, a row the project does not set names the
  value it follows ("Same as all projects: Dark", from [useInheritLabel](./common/useInheritLabel.ts)), and one it sets can
  go back to following. An on/off row gets both from [ScopedSwitch](./common/ScopedSwitch.tsx) (`ScopedClaudeSwitch` for a
  key of Claude Code's own file); a bare switch can show neither.
- Add the row component in a category folder **and** an entry for it in `SETTINGS_ENTRIES` in `catalog.tsx`.
  The page and the search both render from that list, so a row with no entry is neither shown nor found.
  `catalog.test.ts` fails when a `*Row.tsx` is missing from the catalog.
- An entry with `agent` is on the page only while that agent is chosen in the page's agent switch
  ([AgentTabs](./AgentTabs.tsx)); search reaches it whichever agent is on screen, and opening a result switches to it.
  A setting that applies to every agent has no `agent` and belongs on Chat or Permissions, not above the switch.
- Give the entry `keywords` for the words a user might type instead of the label, in English and Turkish, plus the
  setting key (e.g. `'ram cpu bellek memory performance lowResourceMode'`): the trouble as it is felt (`yavaş donuyor
  kasıyor`), what other programs call it, spoken forms. Label, description, box title and category name are already searched
  in every language of the app, and case, accents and endings do not matter ([textSearch.ts](../../utils/textSearch.ts)).
  Leave out a word that people type for another setting: it stands in that one's way. Add what a user types for it to
  [findability.test.ts](./__tests__/findability.test.ts), which wants it among the first three results.

## 4. For naming, use the user's wording as-is

Do not arbitrarily alter labels or key names. Use the text of the words the user used **exactly as-is**.

- If the user calls it `CLAUDE_CONFIG_DIR`, the label is `CLAUDE_CONFIG_DIR` too. Do not change it on your own to ~~`Config Directory`~~.
- Expose unique identifiers such as environment variables, flags and CLI options in their original form.

## 5. Do not create a new section for a single item

A titled box groups **several related items**. Building a whole `section + title + description + input` set
just to add one input is a UI-misuse anti-pattern. Add it as a single `SettingRow`.

- Rows get their box from the catalog: consecutive entries with the same `group` share one titled box
  (e.g. **Computer use by the agent** on Computer & remote access); entries without a group share an untitled one.
  Give a `group` only when it would hold two or more rows, and never one that repeats the page's name.
- Good examples: [SoftWrapRow](./Appearance/SoftWrapRow.tsx), [ClaudeConfigDirRow](./ClaudeCode/ClaudeConfigDirRow.tsx)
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
  Both draw it through [SettingEntryView](./common/SettingEntryView.tsx): one that throws is shown as failed in its place.
- A row can be in the document twice. While a search is typed its page waits behind the results, hidden and as it was
  left, so an `id` or the `name` of a radio group comes from `useId()`.
- What only the computer the app runs on can do has `available: onThisComputer` in the catalog, so a paired device is
  not offered a row that would draw nothing there.
- A row renders a `SettingRow` (`kind: 'row'`). Something larger that cannot be one row, such as the MCP server list,
  is a `kind: 'panel'` entry: it gets its own box on the page and an Open button in search results.
- For common layout, use `SettingSection` / `SettingRow` from [common](./common). `SettingRow` keeps the control beside
  the label and wraps it below only when the two do not fit, so do not add width breakpoints to a row.
- A list inside a panel is built from [SettingDetails](./common/SettingDetails.tsx), as the Plugins and Hooks panels
  are: `SettingListGroup` for each titled part (the app's own, the user's), an item's facts as `DetailList` / `Detail`
  (label and value, the same label width in every item, never a run of `Label: value` lines), names as `NameChips`, a
  state as a `StatusChip` beside the name, and what needs the reader first as an `ItemNotice` under the description.
  An item shows its name, its state, one description and its switch; what it holds is behind one closed line that says
  so in numbers (`ItemFold`, "2 skills · 1 MCP server"). An error, or a field the item cannot work without, is never folded.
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
