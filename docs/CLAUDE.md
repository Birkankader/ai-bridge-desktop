# Principles for writing documentation (docs)

Every agent that adds or modifies documents in this folder follows the principles below.

## Feature Docs system

A feature doc is a **feature guide written for users, not developers**. It is distinct from code comments and design documents.

### 1. Location and folder structure

- All feature docs are managed as **one 'folder' per feature** under the [`docs/features/`](./features/) folder. (Hereafter, an **individual feature doc folder**.)
- Individual feature doc folder names follow these rules:
  - Prefix with a **3-digit numeric index**. (`001`, `002`, …)
  - Write in **English**.
  - Join the index and the feature name with a **hyphen** (`-`).
  - Join the spaces inside the feature name with **underscores** (`_`).
  - Example: `001-editor_context_tag`
- Each individual feature doc folder stores the feature doc as **`en.md`**. Feature docs are written **in English only**; do not add translated versions.

### 2. Meta file (index)

- Under [`docs/features/`](./features/), which gathers the individual feature doc folders, there is [`docs/features/CLAUDE.md`](./features/CLAUDE.md) (hereafter the **meta file**), whose role covers **indexing** the individual feature doc folders.
- When indexing a feature in the meta file, **a single bullet-point markdown link line per feature** is enough.

### 3. Tone and content

- Since the reader is assumed to be a user, write in a **tone and manner similar to release notes**.
- Write what users need to be told **as thoroughly as possible, yet easy to follow**.
- Actively link related **versions, PRs, issues**, etc. to provide enough context.

### 4. Authoring responsibility

- Every feature PR must, wherever possible, **make an effort to write or update a feature doc**.
- Even if the user does not instruct you to write a feature doc, **actively propose writing one**, so the task is not missed unless the user explicitly declines.

## Troubleshooting Docs system

Troubleshooting docs cover **frequently occurring problems that we have not yet been able to fix ourselves, but for which a known workaround exists**. They share their readers with feature docs but have a different purpose — if a feature doc is "what you can do", a troubleshooting doc is "why it doesn't work and how to work around it".

**Even when the cause lies outside us, do not make that the voice of the document.** Even if, factually, it is a platform or OS constraint, putting "because of your environment" up front reads as shifting the blame. What the user experiences is, after all, our product not working. So write the introduction as **"we haven't been able to fix this yet; here is the known workaround instead"**. It is enough to explain the technical cause precisely in each document's `Cause` section.

### 1. What becomes a troubleshooting doc

There is one deciding criterion: **"Can it be solved by fixing our code?"**

| Nature | Handling |
|------|------|
| A bug in our code | Not a troubleshooting doc. **Fix it and release** |
| A constraint of the platform, runtime, OS or desktop environment | Make it a troubleshooting doc |
| Something worked around only by the user adjusting IDE settings themselves | Make it a troubleshooting doc |

Do not keep bugs we have already fixed and shipped in troubleshooting. Users would end up applying unnecessary workarounds.

### 2. Location and folder structure

Unlike feature docs, **split by language folder.** This is because each language needs its own index file (`README.md`).

- All troubleshooting docs go in a **language folder** under [`docs/troubleshooting/`](./troubleshooting/). (`en/`, `es/`, `de/`, `fr/`)
- Individual document file names follow these rules:
  - **Do not number them.** Troubleshooting items have no meaningful order and may disappear once resolved.
  - Write them as an **English slug**, joining words with **hyphens** (`-`).
  - The same item uses the **same file name** in every language folder, because cross-links must work by changing only the path.
  - Example: `wayland-clipboard.md`, `android-studio-jcef.md`

### 3. Index file

- Each language folder has a `README.md` (index). This is not an agent meta file but **a page users click into from the README**.
- List the items in a **table**, with each row giving the document link together with "read this when…". Users must be able to find an item by their own symptom.
- At the end of the index, include an **"If your problem is not here"** section that explains the path for filing an issue and the environment information to include with a report.

### 4. Required element — the language switch line

**Put a language switch line not only in the index but also in every individual document. No exceptions.**

The reason it must not be only in the index is that users **often arrive via a direct link to an individual document**. Someone who clicked an item link straight from an issue reply or the README never goes through the index, so if the document has no switch line, they have no way to reach their own language.

- Its position is **the line right after the document title (`# …`)**, with a blank line before and after.
- The format follows the language switch line of the root `README.md` exactly. It starts with `🌐`, and items are joined with ` | `.
- The language order is fixed as **`en es de fr`**. The index, the individual documents and the root README must all use the same order.
- **The current language is bold** (`**English**`) and not linked. All others are linked.
- Links in an individual document point to **the other language versions of the same item** (`../<lang>/<same-file-name>`). Do not send them to the index — the reader loses the document they were reading.
- This is **why the file name must be kept identical across all language folders**. If the file names differ, these links do not work.

### 5. Required element — the related links chapter

**Every troubleshooting doc must end with a `Related links` chapter. No exceptions.**

This chapter is mandatory because the problems troubleshooting docs cover usually **stay open for a long time since we cannot fix them**, and in the meantime the evidence scatters across many places. If the evidence is not gathered inside the document, the next time anyone looks at the problem the investigation starts over from scratch.

Include **all of the categories below that apply**. Omit categories that don't.

| Category | What | Description |
|------|--------|------|
| Issues in this repository | The main issue, issues merged as duplicates, related issues still open | **Do not add** |
| PRs in this repository | Changes that addressed this problem even partially | **Do not add** |
| Vendor tickets | JetBrains YouTrack, etc. | Add. **Include the open/closed state and the reason it was closed** |
| The same symptom in other projects | Issues in other plugins experiencing the same problem | Add |
| External references | OS and desktop-environment bug trackers, vendor documentation | Add |

**Do not add a description after a dash for issues and PRs in this repository.** The link label already contains `#number — title`, so adding another description after it states the same thing twice.

**List issues and PRs in this repository in descending number order (newest first).** If you arrange them by importance by hand, every new item forces a judgment about where to insert it, and the order diverges between languages. Number order is decided mechanically, so every language always keeps the same order.

On the other hand, **add a one-line description to the other categories.** A vendor ticket's label is just an identifier like `JBR-10222`, so without a description you cannot tell what it is. In particular, **state explicitly when a ticket is still open** — that is where users can vote to raise its priority.

### 6. Required element — last updated date

**Every troubleshooting doc, including the index, states its last updated date. No exceptions.**

Troubleshooting docs **live long but go stale easily.** A workaround becomes unnecessary the moment the vendor fixes the problem, and tickets change between open and closed. Before users trust this document and change their IDE settings, they must be able to tell **when this information was verified**.

**Its position is right below the language switch line**, i.e. before the body starts. If it is at the end of the document, users see the date only after reading the whole workaround and changing their IDE settings. Freshness is **information to judge before reading**, so it belongs at the top.

```
Document title (h1)

Language switch line (🌐 …)

_Last updated: 2026-08-22_

First body section (h2)
```

- Per-language labels: `Last updated` / `Última actualización` / `Zuletzt aktualisiert` / `Dernière mise à jour`
- Use `YYYY-MM-DD` for dates.
- **Update the date every time you change the document's content.** If you don't, a stale date remains, which is worse information than having no date at all.
- Changes that don't alter the content, such as typo fixes, need not update it. The criterion is **"does the user's judgment change?"**
- When you change an item, **update the date in every language version of that item together**. If a translation has not been done yet, it is more honest to leave that language at the old date.

### 7. Tone and content

- As with feature docs, assume the reader is a user.
- Use **Symptoms → Affected environments → Cause → How to fix it → What to keep in mind → When will this go away → Related links** as the default skeleton.
- **Do not hide the cost of the workaround.** If there are side effects, state them, and also say that it can be reverted.
- For verified environments, **write the distribution and version exactly.** Blurring it into "various environments" makes it impossible for users to judge whether their environment applies.
- When it is not a problem in our code, **state that clearly**, but without giving the impression that we are leaving it alone.

### 8. Authoring responsibility

- If you investigated an issue that turned out to be an environment constraint, do not leave the conclusion only in an issue comment — **move it into a troubleshooting doc.** Comments are not searchable and get buried.
- When you add a new item, **reflect it in the index of every language and in the troubleshooting chapter list of the root `README.md` and each of its translations**. Do not stop after adding just one language — the switch lines in the other languages become broken links.
- When a problem is resolved and the document becomes unnecessary, **delete it and remove it from the index.** If a stale workaround remains, users will apply unnecessary settings.
