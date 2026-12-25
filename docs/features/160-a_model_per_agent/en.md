# A model per subagent

A subagent can now run on a model of its own. Give the one that reads documents a model that is good at
documents and the one that writes code a model that is good at code, and the built-in agent sends each
task to the right one.

## How it works

A chat has one model: the one in its model picker. That does not change. What changes is the tasks the chat
hands out. When the built-in agent delegates a task to one of your subagents, and that subagent names a model, the
task's requests go to that model instead of the chat's. The chat itself goes on with its own model, and so
does a task given to a subagent that names none.

So "another model while it thinks" is done by delegation: the lead agent reads the list of subagents, sees which
one runs on which model, and gives the work to the one that fits. It is told this in so many words, and each
subagent's line in its list ends with `[model: <the model>]`.

## Set a subagent's model

Open the subagent (**Subagents & skills** in the sidebar, then **Edit**). The new **Model** field is
under **Read only**:

- Type a model ID, or pick one: the field offers the models your provider lists, without the ones your
  profile uses for code search and speech.
- Leave it empty to use the chat's own model. That is the default, and every subagent you already have
  stays that way.
- The model is one of the chat's provider: the same gateway, key and settings as the chat, only the model
  ID differs.

The subagent's card in the list then shows `Model: <the model>`.

In the file it is the `model:` line of the frontmatter, the same key Claude Code uses:

```markdown
---
description: Reads PDFs, Word and Excel files and reports what they say, with page numbers.
read_only: true
model: Qwen3-VL-Plus
---
Read the document the task names from start to end...
```

## While a task runs

- **Subtasks** (a built-in chat's top bar) shows the model beside the subagent's name on the task's card.
- The task's record in the chat keeps the provider and model it ran on.
- A follow-up to a finished task runs on the subagent's model too.

## When the provider does not have the model

A task never fails because of a subagent's model.

- If your provider lists its models and the subagent's model is not among them, the task runs on the chat's own
  model. The lead agent is told why, and the task's card says so in a line.
- The editor says the same before you save: "The provider does not list this model."
- If the provider gives no list, the model ID is sent as you wrote it. A gateway that does not know it
  answers with its own error, which the task reports.

## What to keep in mind

- **An agent file of Claude Code's** may already have a `model:` line (`opus`, `sonnet`, `haiku`). Until now
  the app ignored it. From this release it is the subagent's model: on a provider that lists its models and has
  no model of that name, such a subagent runs on the chat's model with the note above. `model: inherit` means
  the chat's own model, as in Claude Code.
- **A model changes nothing about what a subagent may do.** Its tools, read-only flag and the approvals its
  work needs are the same on any model.
- **The app's own subagents** name no model. **Customize** one to give it a model.
- **Subagents of a plugin** can name a model in their file, and it is used the same way.
- **Documents are read as text.** `read_file` extracts the text of a PDF, Word or Excel file on your
  computer and sends that text; a scanned page with no text layer still cannot be read, on any model.
- **One provider.** A subagent cannot name another provider profile. A model on another gateway needs a chat
  on that profile.

## Related

- [Subagents as files](../093-agents_as_files/en.md): what a subagent file holds.
- [Make subagents and skills in the app](../152-make_agents_and_skills/en.md): the editor.
- [Subagents in parallel](../131-parallel_child_agents/en.md): how the built-in agent hands out tasks.
- [Model profiles](../066-model_profiles/en.md): the provider and the chat's own model.
