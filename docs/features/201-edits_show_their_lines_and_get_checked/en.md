# After an edit, the agent sees the changed lines and is asked to check them

Two changes to the built-in agent help it notice its own mistakes before you do.

Last updated 2026-11-26.

## The changed lines come back with the edit

Until now a successful `edit_file` or `apply_patch` answered with little more than "written". To see
what the file said after the change, the model had to read the file again, and the models this app
is used with often skipped that step and went on from what they believed they had written.

Now the answer shows the lines around each change, numbered as `read_file` numbers them:

- four lines before and after each changed place, with places that touch joined into one;
- `(3 lines removed here)` where a change only took lines out;
- up to eight places and 4 KiB for one file. A larger change ends with the line to read from, for
  example `[12 more changed regions; read_file from line 340]`;
- for a patch over several files, 6 KiB shared among them, each file getting at least 512 bytes;
- after the formatter ran (Settings › Tools & MCP servers), the lines as the formatter left them.

A file replaced as a whole with `write_file` gets no excerpt: the model wrote every line itself.
Very long lines are cut at 200 characters and end with `[...]`. The chat keeps the full result in its
journal, so an older chat reads as it always did.

## A turn that changed code and ran nothing is asked once to check it

A turn that wrote files and then ended without running a single command after its last write is now
asked, once, to run the project's build or tests (the command its instructions name, or the one that
fits the build files it found), to fix what fails, or to say in one sentence why no command can
check the change. The note names up to five of the files. The transcript shows it as one quiet line,
**files changed and nothing checked them**.

It is not asked:

- when only documentation changed (`.md`, `.mdx`, `.txt`, `.rst`, `.adoc`);
- in plan mode, or in a chat without a project;
- when the reply ends with a question, because it may be waiting for your answer;
- in a delegated child task, whose report already says how its work was checked;
- a second time in the same turn.

Any command that ran counts as a check, whatever its exit code, and so does one you declined; a
call that never started (its arguments were broken, a rule refused it) does not. The agent decides
what a failure means. When the turn also has open steps of its plan, it is first asked about those.

## Good to know

- Both apply to the built-in agent only. Claude Code, OpenCode and DeepSeek Harness chats are
  unchanged.
- Nothing is approved for the agent by either change: a command it runs to check its work still goes
  through the usual approval, unless the chat skips approvals.
- See [Live command output and cleaner tool results](../108-live_output_and_tool_results/en.md) for
  how the other tools answer, and [Native runtime](../../desktop/NATIVE_RUNTIME.md) for the details.
