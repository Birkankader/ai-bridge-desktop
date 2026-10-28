# Odak, round 2: çalışma alanları (workspaces)

The user picked concept 2 (Odak) and asked for a new capability: put two linked projects under one project and drive
prompts through it, so one Claude session works across both. Design only, no product code.

## The model (CLI equivalence)

- A **çalışma alanı** = one **ana proje** (the CLI's working directory) + one or more **bağlı projeler** passed as
  `--add-dir`. CLI equivalent, PowerShell, run in the ana proje:
  `$env:CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1; claude --add-dir "C:\Users\you\Projects\personel-website"`
  (the env var makes the CLI also read the linked projects' CLAUDE.md; it exists in the installed CLI 2.1.300).
- Sessions are saved under the ana proje (the CLI keys transcripts by working directory), so the ana proje cannot change
  later; linked projects can be added or removed. Resuming a workspace session passes the same `--add-dir` list.
- Commands run in the ana proje by default; when Claude runs a command in a linked project, the permission card names
  the place and shows the full command.
- Permission mode is one per session, so it covers every project in the workspace.
- Linking a project mid-chat (from an `@` mention of a file in a project that is not linked) restarts the CLI on the next
  message with `--resume` plus the new `--add-dir`. The user sees "bağlandı", nothing else.

## Visual system

Copy the `:root` tokens, fonts and base classes of `project/odak-calisma.dc.html` verbatim (titlebar, rail, entry/gutter,
prose, steps, ask, dock, composer, chip, toast, btn-small, big, kbd, code). Same window chrome, same 248px rail, same
736px column. Additions, identical in every artboard:

- Project tags: `.ptag { display:inline-flex; align-items:center; gap:5px; height:20px; padding:0 7px; border-radius:6px;
  font:600 11.5px/1 var(--ui); white-space:nowrap; }` with `.ptag::before { content:""; width:7px; height:7px;
  border-radius:2px; background:currentColor; }`.
  ai-bridge: `.p-ab { color:#17523F; background:#E2EFEA; }` — personel-website: `.p-pw { color:#1E5A85;
  background:#E4EEF6; }` — postkit (lists only): `.p-pk { color:#6B4A12; background:#F4ECDD; }`.
- Workspace glyph (inline SVG 18×18): two overlapping rounded squares, back one `#1E5A85`, front one `#1F6B57` with a
  1.5px white outline.
- Paths inside a workspace are written relative to their project and prefixed by the tag: `[personel-website]
  src/data/projects.ts`.

## Shared facts

- Workspace name **AI Bridge ve site**. Ana proje **ai-bridge** (`C:\Users\you\Projects\ai-bridge`, branch
  `Ai-Bridge-UI-Refactor`). Bağlı proje **personel-website** (`C:\Users\you\Projects\personel-website`,
  branch `main`). Other single projects: postkit.
- Workspace session: **Sitedeki AI Bridge kartını güncelle**, started 15:10. Earlier workspace session: "0.13 duyuru
  metni" (dün).
- User prompt (15:10): "Sitedeki AI Bridge kartı eskimiş: hâlâ 0.7 diyor. Sürümü ve durumu ai-bridge'deki gerçek
  bilgiden güncelle, Türkçesini de unutma. README'ye de sitedeki proje sayfasının bağlantısını ekle."
- Claude (15:11, Opus 5.5, Yüksek, Düzenlemeden önce sor): "Sürüm ai-bridge'de `gradle.properties` içinde 0.13. Sitedeki
  kart personel-website'te `src/data/projects.ts` içinde ve 0.7'de kalmış. İkisini eşitleyip README'ye bağlantıyı
  ekleyeceğim, sonra sitenin derlendiğini kontrol edeceğim."
- Steps: [ai-bridge] `gradle.properties` okundu → pluginVersion=0.13 · [personel-website] `src/data/projects.ts`
  okundu → satır 46–90 · [personel-website] `projects.ts` düzenlendi +3 −3, onaylandı 15:12 · [ai-bridge] `README.md`
  düzenlendi +2 −0, onaylandı 15:13 · Yapılacaklar 3 / 4 (sırada: siteyi derle).
- Pending permission (15:14): "Siteyi derlemek için iznin gerekiyor", "Astro sitesini derleyip kartın bozulmadığını
  kontrol eder." Place: personel-website. Command shown as `npm run build`, full command
  `cd "C:\Users\you\Projects\personel-website" && npm run build`. Choices: Evet / Evet, bu oturumda bu
  komuta hep izin ver / Hayır, Claude'a ne yapacağını söyle.
- Context %18 (36k / 200k). Changes: 2 projede 2 dosya, +5 −3.

Diffs (real file content):
`[personel-website] src/data/projects.ts` +3 −3
```
@@ 50
     year: 2026,
-    state: { en: 'Shipping, 0.7', tr: 'Yayında, 0.7' },
+    state: { en: 'Shipping, 0.13', tr: 'Yayında, 0.13' },
     place: { x: 426, y: 301 },
@@ 62
       role: 'Design and code, solo',
-      status: '0.7, released 18 Oct 2026',
+      status: '0.13, released 27 Oct 2026',
@@ 77
       role: 'Tasarım ve kod, tek başıma',
-      status: '0.7, 18 Ekim 2026’da yayımlandı',
+      status: '0.13, 27 Ekim 2026’da yayımlandı',
```
`[ai-bridge] README.md` +2 −0
```
@@ 19
 JetBrains **Settings / Preferences → Plugins → dişli → Manage Plugin Repositories…** üzerinden …
+
+Proje sayfası ve sürüm geçmişi: https://birkankader.com/work/ai-bridge
```

## Artboards (new canvas page "Odak: çalışma alanları", 1440×900, expand fill)

- **2C `odak-alan-olustur.dc.html` Çalışma alanı oluştur.** Behind: the Odak window on a calm "Projeler" page (rows for
  ai-bridge, personel-website, postkit and the workspace once it exists is NOT shown yet; button "Yeni çalışma alanı"),
  dimmed. Front: a centered dialog (≈580px): title "Çalışma alanı oluştur", one-line purpose, Ad field (AI Bridge ve
  site), project list (ai-bridge with "Ana proje" badge and path; personel-website with "Bağlı" and path and a remove
  button), "Proje ekle" (known projects + "Klasör seç…"), the ana proje rule in one sentence, a switch "Bağlı
  projelerin CLAUDE.md dosyalarını da oku" (on), an expanded "Komut satırı karşılığı" with the PowerShell line and a copy
  button, footer İptal / Çalışma alanını oluştur.
- **2D `odak-alan-calisma.dc.html` Çalışma alanında çalışma anı.** Same layout as odak-calisma: title bar shows the
  session title + a workspace chip (glyph + "AI Bridge ve site"); the rail's project switcher shows the workspace (glyph,
  name, "ai-bridge, personel-website"); the transcript shows tags on every step; the ask card shows the place
  (personel-website tag) and the full command line under the short one; the changes bar reads "2 projede 2 dosya
  değişti"; composer placeholder mentions `@` across both projects.
- **2E `odak-alan-inceleme.dc.html` İki projede değişiklikler.** The Odak review sheet (72% from the right, chat dimmed)
  in its second mode: reviewing what this session already changed (both edits approved). Header "Bu oturumdaki
  değişiklikler", "2 projede 2 dosya". Files grouped by project, each project block headed by its tag, branch and git
  state ("main, 1 değişiklik" / "Ai-Bridge-UI-Refactor, 1 değişiklik"). Unified diffs with real lines above. One line
  note being written on the Turkish status line ("Claude'a not: …"). Per file "Düzenleyicide aç". Footer: "Notları
  sıraya ekle" and Kapat; a quiet "Bu mesaja geri sar" link explains rewind covers both projects.
- **2F `odak-alan-bagla.dc.html` Sohbete proje bağla.** A single-project ai-bridge chat ("Tauri kabuğu: pencere ve
  tepsi" or a fresh one) where the user types "Kurulum sayfasındaki metni de güncelle @projects" and the `@` menu is
  open: group "ai-bridge" with matches, then group "personel-website, bu sohbete bağlı değil" with
  `src/data/projects.ts` etc. The highlighted row shows "Bağla ve ekle". The menu footer explains in one sentence what
  linking does and offers "Çalışma alanı olarak kaydet" (checkbox).

Format rules are the same as BRIEF.md (static, no double braces anywhere, escape code, Turkish copy, real buttons,
contrast, no emoji, inline SVG icons).
