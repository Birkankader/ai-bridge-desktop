# A team of yours can review a pull request

When you ask for a review of a Bitbucket pull request, you can now have one of your teams make it.
A team is one of the team templates on **Subagents & skills › Teams**: its subagents read the branch,
each with its own instructions and model, and the app's auditor checks what they found and merges it
into the one review that is saved. The app's own reviewers stay the default, and you can go back to
them at any time.

This adds to [The agent reviews every pull request, and reviews read more](../205-agent_reviews_every_pull_request/en.md)
and to the **Review drafts** tab of [Pull request review](../157-pull_request_review/en.md). Teams
are described in [Teams](../133-team_templates/en.md) and their subagents in
[Make subagents and skills in the app](../152-make_agents_and_skills/en.md). Nothing else about a
review changed: it still posts nothing to Bitbucket, and its comments are drafts until you post the
ones you choose.

## Picking a team

On a pull request's **Review drafts** tab (**Jira & PRs › Pull requests** in the session rail), the
arrow beside **Review with the agent** (it was **Review in**, and is now **Review options**) opens one
menu with two parts:

| Part | Entries |
|------|------|
| **Review in** | The app's own copy of the repository, your clones, the diff alone and **Choose a folder...**, as before |
| **Reviewed by** | **The app's reviewers** (the default, two to four reviewers by the size of the change), then each of your teams with how many of its subagents are on, and **Manage teams...**, which opens the **Teams** tab of Subagents & skills |

- **A team reads the branch.** Picking a team while **The diff alone** is chosen moves the review to
  the app's own copy, and picking the diff alone sets the reviewers back to the app's. A review of
  the diff alone is always the model's.
- **A team needs a subagent that is on.** A team whose subagents are all turned off or gone is listed
  but cannot be picked; its tooltip says why.
- **The choice is shown** under the review's heading ("Reviewed by the team Backend") and in the
  tooltip of **Review with the agent**, and it holds for this pull request while the page is open.
  When the saved review was made by a team that still exists, the next review offers the same team.
- The list follows the **Teams** tab: a team you add, rename or change there, or a subagent you turn on
  or off, shows in the menu at once.

## How a team reviews

- **Its subagents are the reviewers.** Every subagent of the team that is on reads the pull request:
  the ones in its list first, then the ones its steps name, each once. A team's steps are not run as
  a plan here: a review has no plan to approve, and every reviewer is read-only.
- **Each reads the whole pull request** in a read-only checkout of the branch (plan mode), with the
  same context as the app's reviewers (the commits, the Jira issue, what people already said and the
  findings you dismissed), and follows its own file's instructions. It is told it is one of your team,
  to look for what its instructions make it the one to look for, and to say any other problem it
  finds.
- **Each uses its own model** when its file names one, unless the gateway's model list leaves it out;
  otherwise the model of your active provider profile.
- **How many read at once** is the team's own **Tasks at once**, or **Subagents at once** in Settings ›
  Agents & models when the team sets none. The others wait for a place and start as one finishes.
- **The auditor is the app's**, as in every review: it follows your `code-reviewer` subagent's
  instructions and model, checks every bug and risk against the code and merges the reports. When it
  cannot finish, the reports are merged unchecked and the review says so.
- **When the gateway asks for a long wait**, a reviewer that has not started yet does not start, and
  the review stops as other reviews do.
- **When the team cannot review in a checkout** (the copy cannot be fetched, the helper program is
  missing), the app reads the diff alone instead, as it does for its own reviewers, and the review
  says that the team could not.

A team is checked before the review starts: a team that does not exist any more, or has no subagent
that is on, is refused with that reason, and nothing is queued.

## Which team reviewed

The team is saved with the review in `~/.ai-bridge/atlassian-reviews.json`, under `team`: its id,
its name, the subagents that read, the ones left out because they were off or missing, and its colour
and icon, as they were when the review was made. A team you rename or delete later does not change a
saved review.

- **The readiness panel** names the team ("Team Backend") with the team's round mark in place of the
  agent's, and its tooltip says which subagents read, whether the auditor checked them and which were
  left out.
- **The Review drafts tab** marks the review **Team, 3 subagents** (with **unchecked** after it when the
  auditor did not finish), with the same sentence in the tooltip, and an exported PDF names the
  reviewer as the team.
- **While it runs**, the step line says "The team Backend is reading the branch: 1 of 3 done", and the
  **review lane** shows the team's mark and name on its crew unit, on the pull request's row ("Team
  Backend is reading") and as the lane's mark while it leads the crew.

A review made before this version, or by the app's reviewers, has no `team` and is shown as before.

## Automatic reviews

The reviews the app starts by itself, with **Review by itself** on, are always made by the app's
reviewers. A team is used only when you pick it for one review.

## What leaves the computer

Nothing new. Each subagent of the team sends the gateway what a reviewer of the app sends: the pull
request's context and what it reads in the checkout. The team's name and its subagents' names are in
their prompts; the subagents' instructions are their system prompts, as when they work in a chat.

## Not done, and not checked

- A team's steps, its plan and its lead are not used by a review: only its subagents and its number
  at once are.
- The automatic reviews cannot be given a team.
- Reviews by a team were checked with tests against a scripted gateway, not against a live gateway
  with a real team; how long a large team takes on a large pull request is not measured.
