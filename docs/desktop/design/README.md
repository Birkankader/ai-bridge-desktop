# Odak design boards

The [30 October readability brief](odak-readability-2026-10-30.md) and
[three-screen board](odak-readability-2026-10-30.html) define the next UI revision:
wider content, sans-serif replies, clearer agent settings and applied-change review.
They supersede the older width/type decisions below; the older boards remain historical references.

The Claude Desktop-like layout of 5 November 2026
([feature 140](../../features/140-claude_desktop_like_layout/en.md)) supersedes the widths of both: a 288px rail
(240–400px), 32px rows, and an 880px conversation column with the composer at the same width.

[Span](span-2026-11-12.md) (12 November 2026, [feature 161](../../features/161-span_a_new_look/en.md)) is how
all of the above is drawn since then: the same palette, layout and sizes, with a brand gradient for what acts,
is selected or is working, layered shadows, a deeper dark ground and motion that answers something. It lives in
`webview/src/styles/atmosphere.css`.

Static HTML mockups of the design the user chose on 2026-10-27 (concept 2, "Odak", plus the workspace round). They are
the visual reference for milestones R4 and R5 ([ARCHITECTURE.md §9](../ARCHITECTURE.md#9-milestones)). The live canvas
with the user's comments is https://claude.ai/artifact/GxCPVbNTXjwSpBSDzyaTsk; these copies are what implementers read.

Open a file in a browser to see it at 1440×900. The text is demo content in Turkish (the user's language); the app's
strings still come from the i18n catalogs.

| Board | File | Screen |
|---|---|---|
| 2A | `odak-calisma.dc.html` | working moment: rail, one column, tool steps, inline permission card, changes bar, composer |
| 2B | `odak-inceleme.dc.html` | review sheet over 72% of the window: file stepper, unified diff, line comment, reject/accept |
| 2C | `odak-alan-olustur.dc.html` | create a workspace: name, main project, linked projects, "read linked CLAUDE.md" |
| 2D | `odak-alan-calisma.dc.html` | working in a workspace: project tags on paths and steps, permission card naming the place |
| 2E | `odak-alan-inceleme.dc.html` | review across two projects, files grouped by project |
| 2F | `odak-alan-bagla.dc.html` | `@` a file in an unlinked project, link it mid-chat |
| 2G | `odak-alan-secici.dc.html` | workspace and project picker, workspaces above projects |

`workspaces-brief.md` is the brief the workspace boards were drawn from: the model, the tag colours and the glyph.

**One logo (feature 064).** The app icon's arched AB monogram, graphite on ivory, is the product's mark, drawn by
`webview/src/components/WorkbenchMark.tsx` and used everywhere the app shows a logo: the window it starts, the rail's
top row, the review window and the empty chat. The mint `OdakMark` of the first boards is gone. The mark keeps the
icon's own colours; it is not re-tinted by the theme, because at a 18px rail size a tinted version stops reading as
the icon.

Design tokens (light), from the boards' `:root`: `--chrome:#EDF0F3; --ground:#F5F7F9; --card:#FFFFFF; --ink:#1B2430;
--muted:#556070; --line:#DCE1E7; --pine:#1F6B57; --pine-dark:#17523F; --pine-soft:#E2EFEA; --wait:#8A5300;
--wait-soft:#FBF0DC`. Type: Literata (Claude's prose), Instrument Sans (UI), DM Mono (code). Layout: 248px rail,
736px column.
