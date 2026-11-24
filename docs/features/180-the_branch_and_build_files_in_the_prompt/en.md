# The branch and the build files in the agent's prompt

The built-in agent used to start every chat knowing the folder's path and little else about it. Its first steps were often spent finding out which branch it was on and how the project is built, or guessing wrong and running a command the project does not use.

Now its prompt says both.

## What changes

- **The Git branch.** Each request names the branch every project folder is on, such as `Git: on branch feature/KEY-123-fix`, or the commit when it is detached. It is read from the repository's own `HEAD` file, without running Git, and it is read again for every request, so a branch switch during the chat is seen at once.
- **The build files.** The environment the agent is told about lists the build files at the top of each project folder with the tool each one means: `Cargo.toml (cargo)`, `pyproject.toml (Python)`, `pom.xml (Maven)`, a `.sln (dotnet)` and the like, and `package.json` with the package manager its lock file names and the names of its scripts, such as `package.json (pnpm; scripts: build, test, lint)`.
- The same line tells the agent that the build and test commands your project instructions (`AGENTS.md`, `CLAUDE.md`) name come first.

## What does not change

- Only the names of `package.json` scripts are given, never their commands.
- A chat without a project says nothing about Git or build files.
- Nothing is run, nothing is written, and a file that cannot be read is left out.
- The branch goes after the conversation, so a change of branch does not make the provider read the whole chat again.

## Where it lives

`native/prompt/facts.rs`; see "Prompt, project rules and environment" in [NATIVE_RUNTIME.md](../../desktop/NATIVE_RUNTIME.md).
