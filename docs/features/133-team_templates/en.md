# Teams

A team keeps a way of splitting work that you use again: which of your subagents take on a job, how many of
their tasks run at once, and, if you like, the steps they usually follow. Pick a team for a message in a
built-in chat and the lead agent proposes its [plan of tasks](../132-plan_of_tasks/en.md) from it.

A team changes who does the work, never what they may do. The plan it leads to is checked and shown on its
card like any other, and every approval, the sandbox and your hooks apply as always.

## The Teams page

It is the **Teams** tab of **Subagents & skills** in the session rail, after the **Subagents** and **Skills**
tabs, where the subagents a team names are made and edited
([Make subagents and skills in the app](../152-make_agents_and_skills/en.md)). The command palette (Ctrl+K,
"Teams"), **Manage teams…** in the composer's team picker and **Open Teams** in Settings › Commands & skills
go straight to it. It needs no project, and a window left on it comes back on it at the next start.

The page lists your teams as cards: the name, the description, the subagents (one that was turned off or removed
since is marked off), the number of steps and the number at once. A card has **Start a chat**, **Edit**, and
under ⋮ **Duplicate** and **Delete**, which asks first. **New team** saves one named "New team" after you
confirm with **Create team**, and opens it.

## Editing a team

- **Name** and **Description** are saved when you leave the field. Two teams cannot share a name.
- **Subagents**: your enabled subagents, as checkboxes, each with its mark. The general subagent is always
  available; with none checked, it does the work. Renaming a subagent on the Subagents tab changes the name in
  every team that uses it.
- **Appearance**: a colour and an icon for the team, shown on its card and in the team picker. With none
  chosen the default comes from the team's id, so a rename keeps it.
- **Tasks at once**: 1 to 8, or **Same as Settings**, which follows **Subagents at once** in Settings ›
  Agents & models. When the team is used it never goes above that setting as it is then.
- **Steps**: the order the team's subagents work in. A step is numbered, and all it needs is its subagent;
  **Waits for** ticks the steps it starts after. Nothing else has to be written: the title, the
  instructions and the goal are optional, and the lead agent writes what you leave empty for your
  message, from the step's subagent (a reviewer or a refactorer already knows its job). The instructions,
  whether the step only reads, the files it keeps to and what it starts from fold under **Instructions
  and details**, open on a step where one of them is written.
  - With no steps yet, **A step for each subagent, in order** makes one step for each of the team's
    subagents, each waiting for the one before; **Add a step** adds one with the next subagent no step has.
  - A step that comes to wait for one step that writes starts from that step's result, so a reviewer
    after a writer reads what it wrote; you can change it under the details.
  - Add, remove and reorder steps; they are saved with **Save steps**. When a step cannot be saved (a
    subagent that is not in the team, steps that wait for each other in a circle), the reason appears under
    that step and nothing is saved.
  - A goal an earlier version saved stays editable above the steps; a team without one shows no goal.

You can also make a team from a plan the lead proposed: **Save as team template** on the plan card keeps
the plan's subagents, its number at once and its steps (locks are not kept; they belong to one chat), and
**Open in Teams** opens it. The card still waits for your answer.

## Using a team

Once you have a team, the composer of a built-in chat has a **Team** button beside the model. It lists your
teams with their subagents and steps, previews the steps of the one you point at, and offers **No team** and
**Manage teams…**; you can type to filter and use the arrow keys. While a team is picked the button shows its
name, and a line above the composer says what will happen: with steps, the lead proposes a plan from them for
you to approve; without, the lead uses the team's subagents if the work splits.

**Start a chat** on a card (or "Start a chat with team …" in the palette) opens a new chat in the window's
project with the team already picked. It needs an open project, and new chats must start on the built-in
agent (Settings › Agents & models); otherwise the button says which is missing.

A team belongs to one message: after you send, the picker is empty again. When you send, the app reads
the team as it is at that moment and the message keeps that copy, so a later change to the team does not
change what an earlier message said. The lead agent reads it after your message: the subagents to use, the
ones that are no longer available and should be left out, the number at once, and the steps to propose
its plan from with `propose_task_plan`, changed to fit what you asked. Your message shows which team it
carried.

A team that was deleted before you sent refuses the send with a reason, and nothing is sent. A message
that carried a team offers neither **Regenerate** nor **Edit and resend…**; use **Fork conversation from
here** in its ⋮ menu.

## Where teams live

Teams are yours and global: `~/.ai-bridge/native-team-templates.json`. A project is never read, so nothing
in a repository can become a team you pick. A file that cannot be read offers no teams and says so on the
Teams page and in the picker; it is left as it is until you save a team, and that save first keeps the old
file beside it as `native-team-templates.json.bad`.

## Not covered

- Picking a team does not start anything by itself: the lead agent decides from your message whether the
  work needs a plan, and whether it follows the steps is up to the model.
- Other agents (Claude Code and the external agents) do not offer teams.
- Teams cannot be shared, imported or read from a project.
