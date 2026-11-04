# Team templates

A team template keeps a way of splitting work that you use again: which of your agents work on it, how
many of their tasks run at once, and, if you like, a [plan of tasks](../132-plan_of_tasks/en.md) to start
from. You pick one for a message in a built-in chat, and the lead agent proposes its plan from it.

A template is a choice, not a permission. The plan it leads to is checked and shown on its card like any
other, and every approval, the sandbox and your hooks apply as always.

## Making a template

- **On a plan card**: **Save as team template** keeps the plan as it is on the card: the agents its steps
  name, its number at once and its steps as a skeleton. Locks are not kept; they belong to one chat. The
  card still waits for your answer.
- **In Settings › Behaviour & permissions › Team templates**: **Add a team template** adds one named
  "New team", which you then change in place.

## Changing and deleting

Every change in Settings is saved as you make it: the name and the description when you leave the field,
the agents, the number at once and **Remove the plan skeleton** at once. **Delete** deletes the template.

- **Name**: two templates cannot share a name.
- **Agents**: your enabled agents. A template names only enabled agents; one that was turned off or removed
  since stays listed, marked off, so you can take it out.
- **Tasks at once**: 1 to 8, or **Child agents at once** (Settings › Agents & models), the default. When the
  template is used it never goes above Child agents at once as it is then.
- **Plan skeleton**: shown as its number of steps. A step of the skeleton can only use one of the
  template's agents.

## Using a template

In a built-in chat, the attach menu (the paperclip) lists your templates under **Team**. Pick one and a
**Team: name** chip appears beside your other attachments; a message carries one team, so picking another
replaces it, and × removes it.

When you send, the app reads the template as it is at that moment and the message keeps that copy, so a
later change to the template does not change what an earlier message said. The lead agent reads it after
your message: the agents to use, the ones that are no longer available and should be left out, the number
at once, and the skeleton to propose its plan from with `propose_task_plan`, changed to fit what you asked.
Your message shows which team it carried.

A template that was deleted before you sent refuses the send with a reason, and nothing is sent.

## Where templates live

Templates are yours and global: `~/.ai-bridge/native-team-templates.json`. A project is never read, so
nothing in a repository can become a team you pick. A file that cannot be read offers no templates and says
so in Settings and in the attach menu; it is left as it is until you save a template, and that save first
keeps the old file beside it as `native-team-templates.json.bad`.

## Not covered

- The skeleton cannot be edited step by step in Settings. Save a changed plan from a plan card instead.
- Picking a template does not start anything by itself: the lead agent decides from your message whether
  the work needs a plan.
- Other agents (Claude Code and the external agents) do not offer team templates.
