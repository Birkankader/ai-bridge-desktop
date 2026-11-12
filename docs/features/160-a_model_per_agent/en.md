# A model per agent

An agent can now run on a model of its own. Give the agent that reads documents a model that is good at
documents and the agent that writes code a model that is good at code, and the built-in agent sends each
task to the right one.

## How it works

A chat has one model: the one in its model picker. That does not change. What changes is the tasks the chat
hands out. When the built-in agent delegates a task to one of your agents, and that agent names a model, the
task's requests go to that model instead of the chat's. The chat itself goes on with its own model, and so
does a task given to an agent that names none.

So "another model while it thinks" is done by delegation: the lead agent reads the list of agents, sees which
one runs on which model, and gives the work to the one that fits. It is told this in so many words, and each
agent's line in its list ends with `[model: <the model>]`.

## Set an agent's model

Open the agent (user menu › **Agents & skills** › **Agents**, then **Edit**). The new **Model** field is
under **Read only**:

- Type a model ID, or pick one: the field offers the models your provider lists.
- Leave it empty to use the chat's own model. That is the default, and every agent you already have stays
  that way.
- The model is one of the chat's provider: the same gateway, key and settings as the chat, only the model
  ID differs.

The agent's card in the list then shows `Model: <the model>`.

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

- The task board (a built-in chat's top bar) shows the model beside the agent's name on the task's card.
- The task's record in the chat keeps the provider and model it ran on.
- A follow-up to a finished task runs on the agent's model too.

## When the provider does not have the model

A task never fails because of an agent's model.

- If your provider lists its models and the agent's model is not among them, the task runs on the chat's own
  model. The lead agent is told why, and the task's card says so in a line.
- The editor says the same before you save: "The provider does not list this model."
- If the provider gives no list, the model ID is sent as you wrote it. A gateway that does not know it
  answers with its own error, which the task reports.

## What to keep in mind

- **An agent file of Claude Code's** may already have a `model:` line (`opus`, `sonnet`, `haiku`). Until now
  the app ignored it. From this release it is the agent's model: on a provider that lists its models and has
  no model of that name, such an agent runs on the chat's model with the note above. `model: inherit` means
  the chat's own model, as in Claude Code.
- **A model changes nothing about what an agent may do.** Its tools, read-only flag and the approvals its
  work needs are the same on any model.
- **The app's own agents** (the GIS agents) name no model. **Customize** one to give it a model.
- **Agents of a plugin** can name a model in their file, and it is used the same way.
- **Documents are read as text.** `read_file` extracts the text of a PDF, Word or Excel file on your
  computer and sends that text; a scanned page with no text layer still cannot be read, on any model.
- **One provider.** An agent cannot name another provider profile. A model on another gateway needs a chat
  on that profile.

## Related

- [Agents as files](../093-agents_as_files/en.md): what an agent file holds.
- [Make agents and skills in the app](../152-make_agents_and_skills/en.md): the agent editor.
- [Parallel child agents](../131-parallel_child_agents/en.md): how the built-in agent hands out tasks.
- [Model profiles](../066-model_profiles/en.md): the provider and the chat's own model.
