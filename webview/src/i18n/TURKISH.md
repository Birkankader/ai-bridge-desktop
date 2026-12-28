# Turkish wording

The Turkish catalogs (`locales/tr/*.json`) speak with one voice. This page is that voice; `__tests__/turkishWording.test.ts`
fails on the forms and words it rules out.

## Address: siz

The app speaks to the user as **siz**.

- A sentence that speaks to the user uses the siz forms: *seçin*, *yapabilirsiniz*, *sizi bekliyor*, *seçtiğiniz*,
  *emin misiniz?*. Never *sen*, *seni*, *sana*, *senin*, *-abilirsin*, *-iyorsun*, *seçtiğin*, *misin?*.
- A button, a menu item, a tab, a title or a column head is the bare verb or a noun phrase, as Windows and macOS write
  Turkish: *Kaydet*, *Sohbet başlat*, *Yeniden dene*, *Ekipler*.
- A confirmation may ask impersonally: *Silinsin mi?*, *Devam edilsin mi?*.
- Text written in **the user's own voice** keeps it: a starter or an example prompt that goes to the agent as the
  user's message (*Bu projenin amacını açıkla*, *açtığım pull request'lere bak*), and text sent to a model. It is
  not the app speaking to the user.

## Terms

One word per thing. Product names, file names, settings keys and protocol names stay as they are
(`SKILL.md`, `prompt_cache_key`, *OpenAI Chat Completions*, *MCP*, *Jira*, *Bitbucket*).

| English | Turkish | Not |
|---|---|---|
| chat, conversation, session (a chat) | **sohbet** | oturum, konuşma, chat |
| sign in, sign out | **oturum aç**, **oturumu kapat** | (the only use of *oturum*) |
| speech (dictation) | **konuşma** (*Konuşmadan yazıya*) | (the only use of *konuşma* as a noun) |
| the agent's memory | **hafıza** | bellek |
| RAM | **bellek** | (the only use of *bellek*); cache is **önbellek** |
| mode (permission, plan, full access) | **mod** | kip |
| skill | **beceri** | yetenek, skill |
| a model's capabilities | **özellikler** (*Model özellikleri*) | yetenekler |
| checkpoint | **kontrol noktası** | checkpoint |
| hook | **hook**, a suffix after an apostrophe: *hook'lar*, *hook'u* | kanca |
| plugin | **eklenti** | plugin |
| prompt | **istem**; system prompt **sistem istemi** | prompt, prompt'u |
| branch | **dal** | branch |
| git worktree (a separate checkout of a task) | **worktree** | çalışma ağacı |
| working tree (the files of a checkout) | **çalışma ağacı** | worktree |
| the session rail | **kenar çubuğu** | oturum şeridi |
| environment (a place to work in: one project or several folders) | **ortam** | çalışma alanı |
| agent, child task, lead agent | **ajan**, **alt görev**, **ana ajan** | |
| subagent (a helper a chat hands work to; *ajan* alone is the program a chat runs on) | **alt ajan** | ajan, yardımcı ajan |
| schedule, scheduled (a message, a task) | **zamanla**, **zamanlanmış** | planla, planlanmış |
| board (of Jira) | **pano** | (the app's own page is *Jira ve PR'lar*) |
| tool, command, turn | **araç**, **komut**, **tur** | |
| gateway, provider | **ağ geçidi**, **sağlayıcı** | |
| pull request, commit, build, diff, changelog | kept in English, a suffix after an apostrophe: *pull request'ler*, *commit'i*, *build'ler*, *diff'ler*, *changelog'u* | |
| token (what a model reads and writes; what signs in to a server) | **token**, a suffix after an apostrophe: *token'ı*, *token'lar* | belirteç, jeton |
| coin (the office's music box and foosball) | **jeton** | (the only use of *jeton*) |
| message | **mesaj** | ileti |
| the box a message is written in (message box, never *composer* on screen) | **mesaj kutusu** | mesaj alanı, giriş alanı, yazı alanı, sohbet kutusu |

A panel or a button named in a sentence uses its Turkish name as the screen shows it, never the English one.

A settings page named in a sentence takes its name from the navigation, in both languages, and is never typed:
`Ayarlar › $t(settings:nav.model)`. A page that is renamed is then renamed in every sentence. The name can change, so an
ending goes on a word after it, never on the name: a page is a *sayfa* (*… sayfasında*), a box on it a *bölüm*
(*… › Web araması bölümünde*). `__tests__/settingsPageNames.test.ts` fails on a name written by hand.
