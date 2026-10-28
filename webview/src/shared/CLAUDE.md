# shared Folder Rules

`webview/src/shared/` holds the types, enums and small pure helpers that the webview and the Rust host both reason
about. There is **one copy**, here: the Node backend (`backend/src/shared`) and the Kotlin mirror are gone.

## Rules

1. Edit the file here; nothing has to be copied anywhere. Tests for shared code live in `__tests__/`.
2. `message-type.ts` is the single source of message names. The Rust core generates its `MessageType` enum from it at
   build time (`desktop/crates/ai-bridge-core/build.rs`, which fails the build when a member's value differs from its
   name or a name appears twice), and a Rust test compares the generated enum with this file member for member.
   Adding a member is therefore the whole change on the name side; then give it a handler in
   `desktop/crates/ai-bridge-core/src/handlers/` (or none, for a push the core only sends).
3. Remove a member only when no code sends, handles or subscribes to it: grep `webview/src` and `desktop/crates`
   (leave out `target/`) for the name first, and take out a handler the core registered for it in the same change.
   Never remove a member the core pushes or the webview listens to.
4. Document the meaning of every new member in an English comment, including its direction (inbound webview→host,
   outbound host→webview, or fire-and-forget).
5. A few files hold values the Rust core keeps its own copy of (`tool-decision.ts`, `harness.ts`, `mcp.ts`,
   `cli-update.ts`, ...). When you change one of those values, change the Rust side in the same change: grep
   `desktop/crates` for the file name to find the module that ports it.

## Purpose

Names and values that both sides must agree on live in one place, so a change to one cannot drift from the other.
