# Claude Code for Acme 0.34: IDEA 2023 compatibility

Validated on 2026-09-24. Minimum supported IDE is IDEA 2023.1 (build 231).
Compilation uses the 2023.1 SDK; distributed classes target Java 17.

490 Kotlin tests passed; IDEA 2023.1 chat editor/composer and clean shutdown smoke passed. Verified on 2023.1, 2023.2, 2023.3, 2024.2.6 and 2026.2 EAP.

`verifyPluginProjectConfiguration` passed. Plugin Verifier reports Compatible on the listed IDEs. ZIP descriptors and all base class-file versions were independently checked; development smoke plugins are excluded from ZIPs.

Runtime checks used macOS ARM64 / JBR 17. Windows runtime was not exercised. Packages are local and have not been published.

Full report and packages: `/Users/birkankader/Documents/Plugin/releases/idea-2023.1-2026-09-24`.
Logs: `/Users/birkankader/Documents/Plugin/validation/idea-compatibility-2023/`.

## IDEA 2026 follow-up

The unchanged distribution ZIP passed Plugin Verifier on IDEA 2026.1 (261.22158.277; offline with installed IDE dependencies) and 2026.2 EAP (262.8117.19). The verification matrix now includes both IDEs; Gradle project configuration checks passed. Teamwatch has one deprecated JBUI.scale(float) usage, with no binary compatibility errors. No 2026 runtime UI test was performed.

Logs: `/Users/birkankader/Documents/Plugin/validation/idea-compatibility-2026/`. Older published archives and the Arcade 2019 legacy feed remain untouched; no publication was performed.
