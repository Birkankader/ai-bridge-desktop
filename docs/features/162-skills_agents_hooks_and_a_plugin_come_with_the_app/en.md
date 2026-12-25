# Skills, subagents, hooks and a plugin come with the app

A fresh install used to have one skill and the GIS subagents, and everything else was yours to write. AI Bridge now ships a working set for everyday development: eight more skills, seven more subagents, three hooks and a plugin of Git workflows. They are part of the app itself, so **an update brings new ones and new versions of the old ones**, and nothing is ever written into your own folders.

Everything here is on after the update and has its own switch. Nothing of it grants a permission: a skill is text the agent reads, a subagent still asks for every approval, and a hook can only refuse or ask.

## Skills

Start one with its `/` command, on any agent; the built-in agent also picks one up by itself when a request fits ([Custom commands and skills](../069-custom_commands_and_skills/en.md)). They are listed on the **Skills** tab (**Subagents & skills** in the sidebar), each with a switch.

| Skill | What it does |
|------|------|
| `/review-changes` | Reviews a change, a branch or a file for defects that would reach users, and reports each with file, line, a failing case and a fix. Changes nothing unless asked. |
| `/security-audit` | Follows untrusted input to where it can do harm (injection, paths, access checks, secrets, requests made for the user) and reports each weakness with the exploit and the fix. |
| `/debug-failure` | Reproduces a failure, narrows it down by evidence, fixes the cause where it starts and proves it with a test that fails without the fix. |
| `/write-tests` | Writes tests in the project's own framework and style, checks that each one can fail, runs them and reports the output. |
| `/refactor` | Restructures code without changing what it does, in small steps that each keep the tests green. |
| `/write-docs` | Writes a README, a guide, reference or comments from what the code really does, and runs every command and example it mentions. |
| `/explain-codebase` | Explains how a project or a feature works, or where something happens, with file and line references. Changes nothing. |
| `/optimize-performance` | Measures first, finds where the time really goes, changes that one place and measures again. |
| `/develop-with-subagents` | As before: development, tests and validation each in a separate subagent ([Develop with subagents](../076-develop_with_subagents/en.md)). |

A skill folder of the same name in `~/.ai-bridge/skills/` replaces the app's, as before. To change one, open it on the Skills tab and press **Customize** to make it your own.

## Subagents

The built-in agent can hand a task to a named subagent ([Subagents as files](../093-agents_as_files/en.md)). Besides the [ones for GIS work](../126-gis_agents/en.md), it now has these, listed on the **Subagents** tab with their switch:

| Subagent | What it does |
|------|------|
| `code-reviewer` | Reviews a change for defects and reports them. Read-only. |
| `security-reviewer` | Reviews code for security weaknesses and reports them. Read-only. |
| `codebase-explorer` | Answers a question about the project by reading it and returns the conclusion with file and line references. Read-only. |
| `debugger` | Finds the root cause of a failure, fixes it and adds a test. |
| `test-writer` | Writes and runs tests; it does not change production code, and a defect it finds is a finding. |
| `docs-writer` | Writes or updates documentation and checks every command in it. |
| `refactorer` | Restructures code in small steps with the tests green. |

A read-only subagent runs in plan mode in your own folders: it cannot edit files or run commands. The others work in their own copy of the project, and you approve their changes when the lead agent applies them. Each of them can be given its own model ([A model per subagent](../160-a_model_per_agent/en.md)) by making a copy of your own on the Subagents tab.

## Hooks

Settings › Permissions has the box **Checks that run in every mode**, with three checks and a switch for each. They are hooks built into the app: they start no command, read nothing from your project and see only the one tool call they are asked about. Your own hooks, in Settings › Plugins & hooks, work as before ([Hooks](../072-hooks/en.md)).

| Check | What it does |
|------|------|
| Ask before commands that cannot be undone | Shows the approval card, **in every mode, Bypass permissions included**, before a command that discards work or data: `git reset --hard`, a forced `git push` (not `--force-with-lease`), `git clean -f`, `git checkout .` and `git restore .`, `git stash drop` and `clear`, history rewriting, deleting the root, the home folder, a drive, the current folder or `.git` recursively, formatting a disk, and `DROP` or `TRUNCATE` through a database client. |
| Keep lock files to the package manager | Refuses a hand edit of `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock`, `Cargo.lock`, `poetry.lock`, `go.sum` and the like, and tells the agent to change the manifest and run the package manager. |
| Ask before a secret is written into a file | Shows the approval card, in every mode, when the text about to be written holds a private key or an access token of a known service (AWS, GitHub, GitLab, Slack, Stripe, Google, Anthropic). The message never repeats the secret. |

When one of them steps in, the chat shows a row that says which check and why, with a button to its setting. A call nobody objects to leaves no trace and costs nothing.

Two things to know:

- In Bypass permissions a chat no longer runs the commands of the first check unasked. It stops at the card and waits for you. A run with nobody to answer (a scheduled task, `aib` from a console) declines the command instead and the agent goes on. If you want the old behaviour, turn that check off.
- These hooks are a net under mistakes, not a wall. A command written to get past them gets past them; the sandbox and the approval modes are what decide.

## A plugin: Git workflows

Settings › Plugins & hooks lists a plugin named `git`, marked **From AI Bridge**, with four skills:

| Skill | What it does |
|------|------|
| `/git-commit` | Reads the real changes, groups them into commits that each do one thing and writes the messages in the style your repository already uses. Never pushes. |
| `/git-pull-request` | Reads every commit of the branch against its base and writes a title and a description a reviewer can act on. Pushes or opens it only when told to. |
| `/git-resolve-conflicts` | Resolves each conflict from what both sides meant, then builds and runs the tests before continuing the merge or rebase. |
| `/git-release-notes` | Writes what changed for users since the last release, from the commits, in the format of your earlier notes. |

One switch turns the whole plugin on or off. It has no hooks and no MCP servers, so there is nothing further to allow, and it cannot be deleted. A plugin of your own named `git` replaces it ([Plugins](../121-plugins/en.md)).

## Turning things off

| What | Where | Remembered in |
|------|------|------|
| A skill | Subagents & skills › Skills | `~/.ai-bridge/native-skills.json` |
| A subagent | Subagents & skills › Subagents | `~/.ai-bridge/native-agents.json` |
| A hook of the app | Settings › Permissions › Checks that run in every mode | `~/.ai-bridge/native-app-hooks.json` |
| The `git` plugin | Settings › Plugins & hooks › Plugins | `~/.ai-bridge/native-plugins.json` |

Only what you turned off is written down, by name, so a later update adds its new items switched on and leaves your choices alone. If the file of the hook choices cannot be read, every check of the app is on (they protect) and the page says so.

## What it costs

The built-in agent sees the name and one-line description of every enabled skill and subagent in each request: about 3 KiB more than before for the skills and 1.6 KiB for the subagents. The full text of a skill is read only when it is used. If you never use some of them, turning them off makes every request that much smaller.

## Not verified yet

The texts were written for this release and have not been tried against a live model on the gateway, so how often the model picks the right skill or subagent by itself is not known. The settings pages were tested in code, not looked at in the running app.
