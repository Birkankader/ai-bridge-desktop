# What the whole-app review fixed

On 2026-11-03 six reviewers read the whole app, built-in agent first, and found 50 problems. Most of
them could stop or damage a chat that is meant to run for days. This page says what changed for you.
A fix that changes a feature with its own guide is told there too, and linked here.

The Claude Code CLI adapter, the OpenCode and DeepSeek harnesses and the built-in agent's Anthropic
path were not part of the review and did not change.

## A chat that runs for days stays open

- **A bad attachment is an error on that message, not on the chat.** An image whose name says PNG
  but holds a JPEG, broken image data, more than 20 MiB of images in one message, a text file that
  changed or went away while its message waited in the queue, or a disk error used to leave the chat
  refusing every later message and failing to open again. Now that one message says why, the chat
  opens, and the next message runs.
- **A folder that is gone does not stop the chat.** Removing a linked folder, or one that is briefly
  not there, used to make every message of a chat that once edited it fail. File changes and restore
  points of folders that are not there today are left aside, and count again when the folder comes
  back.
- **A stray file does not stop the project.** A file such as Windows' `desktop.ini` in the chats'
  folder stopped every turn in the project. It is skipped now, and when another chat holds an
  unfinished change, the error names that chat.
- **A crash while a subagent's result was saved** marks that one task for inspection instead of
  keeping the main chat from starting another turn.
- **A chat's own small files are written safely.** Its metadata is written as a new file, flushed
  and only then put in place, and one that cannot be read is rebuilt from the chat's journal, so a
  power cut right after a chat was created no longer blocks sending or deleting it. A stored copy of
  a file that a failed write left half-written no longer breaks every later edit with the same
  content: it is replaced.
- **The record kept for Restore is bounded.** A chat keeps its last 2048 file changes; past that the
  oldest settled ones are pruned at the start of a turn, with the stored copies nothing else needs.
  Only records that changed are written again at a turn's start, so a turn does not start more
  slowly as the chat grows. Restoring to a turn older than what was pruned, or reverting a whole edit
  of a file whose oldest edits were pruned, is refused with the reason rather than done in part.
- **A gateway that keeps the stream open after the reply** no longer holds the turn forever: the
  wait for usage numbers after a finished reply is one fixed 30 seconds, and keep-alive messages do
  not extend it.
- **A reply cut off inside its last piece** keeps what arrived before it, as a reply cut off between
  pieces already did.
- **The reason a reply ended is read whatever its case.** `STOP` is the same as `stop`, and a reason
  the app does not know no longer throws a good reply away: it counts as a stop, or as tool calls
  when the reply has them, and is noted for diagnosis.
- **A goal's check** that gets a broken, empty or cut-off answer asks again and then waits, instead
  of pausing the goal. See [Goals](../077-goal/en.md).
- **A branch of a chat can be made** when one line of its journal cannot be read: the line is left
  out of the branch as it is left out of the chat.
- **Results of earlier subagent tasks.** One whose source cannot be vouched for is left out, with a
  notice said once; the others are still brought into the chat. Before, one such result kept them
  all out and the notice came again at every turn.
- **Leftovers of a crash are cleared.** Temporary folders left while a chat was branched or
  imported, and a snapshot's temporary index, are removed once they are an hour old.
- **The import from releases up to 0.39** (`~/.claude-code-for-acme`) runs once even when one of
  its files cannot be copied. It used to run at every start and bring back files you had deleted
  since. A link to a folder in the old data is left out instead of followed round and round.
- **A tool call whose arguments are not an object** (`null`, a list, a text) is answered to the model
  as an error and the turn goes on; the window draws it too. See
  [A built-in chat goes on when you leave it](../128-a_chat_goes_on_when_you_leave_it/en.md).
- **A chat an older release broke opens again.** An older version could save two records of a chat
  under one number, and such a chat then refused to open. Now, when the chat is opened to send, the
  records that reused a number are left out, never renumbered, and only when the rest then reads as
  a whole; only reading a chat changes nothing. The history as it was is kept in the chat's folder as
  `journal.before-repair-<digest>.jsonl`, and one line in the chat says how many records were left
  out. A history with any other damage is still refused and left as it is.

## Commands and tools

- **A typographic apostrophe** (`git commit -m "user’s fix"`) runs in PowerShell as typed, a folder
  whose name holds one works, and a file name with one reaches your formatter as a name, never as
  code.
- **`git_switch`** handles a renamed file whose name has letters such as `ö` or `ğ`, where it used to
  stop the turn, and no longer cuts plain names wrong.
- **`git_diff`** names a changed secret file but shows none of its lines. See
  [Live command output and cleaner tool results](../108-live_output_and_tool_results/en.md).
- **Command output on Windows.** What a program prints in the console's code page (Turkish
  `ı ş ğ ü ö ç`, say) reaches the model as those letters instead of `�`.
- **Revert from the review** compares the file again once it holds it, so a write that came between
  the preview and your click is never overwritten.
- **Deny rules see through launchers** such as `timeout`, `nice`, `exec` and `.`. See
  [Permission rules](../065-permission_rules/en.md).
- **File tools never write into `~/.ai-bridge`**, where your grants live. See
  [Bypass permissions](../081-bypass_permissions_on_the_built_in_agent/en.md).
- **MCP tools by their Claude Code names.** Hooks match `mcp__<server>__<tool>` (see
  [Command hooks](../072-hooks/en.md)), and an agent file's `tools` list names MCP tools the same way
  (see [Agents as files](../093-agents_as_files/en.md)).
- **Earlier in the same work:** the `@` index command is read from your global Claude settings only
  ([@ file mentions](../015-file_mention_submodules_and_filesuggestion/en.md)), **Enable these hooks**
  grants only what the page showed ([Command hooks](../072-hooks/en.md)), a bare name in `cmd` runs
  the program on your PATH ([Commands without the Windows sandbox](../124-commands_without_sandbox/en.md)),
  and a `.git` folder reached through a short name such as `GIT~1` still asks
  ([Bypass permissions](../081-bypass_permissions_on_the_built_in_agent/en.md)).
- **A project's own `@` index command can be trusted.** A `fileSuggestion` command in a project's
  `.claude/settings.json` or `settings.local.json` still never runs by itself. A line above the input
  names the project and the command and offers **Trust this command**, and the project tab of the
  `fileSuggestion` row (Settings › Behaviour & permissions) offers **Trust** and **Stop trusting**.
  Trust is kept for that folder and that exact command text, so an edited command asks again; trusted,
  it builds the `@` list in that project ahead of your global command. See
  [@ file mentions](../015-file_mention_submodules_and_filesuggestion/en.md).
- **Your grants are signed by this install.** Enabling hooks, a plugin or its hooks, or an MCP
  server's launch now also records an HMAC-SHA256 under a key of this install, kept in Windows
  Credential Manager (`ai-bridge/grant-key`) or, elsewhere, in `~/.ai-bridge/grant-key` (mode 0600 on
  Unix). A grant this install did not sign enables nothing: one written by hand, brought from another
  computer or written by anything else that reached the grant files. **After this update, hooks,
  plugins and MCP servers you had enabled are off until you enable them once more**; the chat and
  Settings say so. A stored MCP server can no longer use the id of the app's own computer-use server.
  A command that runs outside the sandbox runs as you and could read the key too, so for commands the
  sandbox and the file tools' refusal of `~/.ai-bridge` are still the boundary. See
  [Command hooks](../072-hooks/en.md) and [Plugins](../121-plugins/en.md).

## MCP servers, sign-in and the provider

- **A change to one MCP server touches only that server**, and a server a plugin no longer provides
  ends. See [MCP connections a chat keeps](../119-mcp_connections_kept_per_chat/en.md) and
  [Plugins](../121-plugins/en.md).
- **Signing in to an MCP server or a provider.** A stray request to the sign-in's callback address
  with the wrong `state` is turned away and the sign-in keeps waiting for the real one; it used to
  end the sign-in. A long error from the issuer is shortened by characters, so a message in Turkish
  or another script can no longer crash it.
- **Two chats renewing one login.** When the issuer refuses the second renewal because the first
  already used the token, the login the first chat just saved is kept instead of being cleared.
- **The cache fallback forgets.** A gateway that refused the cache markers once is asked again after
  an hour, and only the option whose removal helped is remembered. See
  [Prompt caching](../083-prompt_caching/en.md).
- **Z.ai's error codes are read by what they mean.** An error inside a Z.ai stream is judged by the
  HTTP status Z.ai documents for its code. A parameter, model or sign-in error (1000, 1001, 1003,
  1005, 1210 to 1215, 1221, 1222) ends the turn with Z.ai's own words instead of being asked again
  without end. A rate limit, a used-up balance or plan quota (1113, 1302, 1305, 1308 to 1321) and a
  server error (1200, 1230, 1234) are waited out as before, because a chat may run for days. 1261
  (prompt too long) is a full context, and the conversation is summarized.
- **A content filter refusal says what to do.** When Z.ai's filter (1301) refuses a request, the text
  it judged is in the history that every later request sends, so asking again cannot help. The turn
  ends at once with that reason: edit or rewind that message, or start a new chat. The request is no
  longer sent again without its images or tools first.

## Access from another device

Removing a device saves first, a pairing request that never sends its body is let go, connections
are bounded, a page that loads again ends the shells its earlier page opened, and an emptied port
field keeps the port. See [Access from another device](../116-access_from_another_device/en.md).

## The window

- **Long chats stay quick.** The window used to do work as large as the whole chat for every piece
  of a streamed reply and to keep every piece. The built-in agent's streamed records are now joined
  as they arrive, the screen is updated once per frame, and a repeated record is recognised by its
  sequence number. While the chat runs, the **AI Bridge event records** dialog says that the pieces
  of a reply are shown joined and the provider's frames without their original data; reopening the
  chat shows every record as it was saved, and nothing is trimmed on disk.
- **Dismissing the cards declined while you were away** hides that list for that chat only.
- **A reason you type when you decline a subagent's card** reaches the subagent.
- **New chat** on an offer to start one no longer shows the last records of the chat you left.
- **An environment's longer chat list** keeps as many rows as it showed when the list refreshes,
  instead of dropping back to 20.

## Not changed yet

- **Z.ai's error codes have not been checked against a live request.** The reading above follows
  Z.ai's documentation ([error codes](https://docs.z.ai/api-reference/api-code)); a live GLM request
  that triggers them needs your own gateway key.
- **The helper browser's debugging port** is still a loopback TCP port. Its browser uses a throwaway
  profile, so your own browser's cookies are not in it; moving it to a pipe is a larger change.
- **Plugins are read and hashed each time they are used.** That costs a little time and is on
  purpose: what runs is always what you enabled.
