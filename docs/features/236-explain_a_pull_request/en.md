# Understand a change somebody else made

Reading a colleague's pull request often takes longer than it should: the diff says which lines changed, not what the
change does, why it was made or what one has to know to follow it. **Explain** on a pull request has the built-in agent
read the branch and write that down, as a page you read in chapters.

## Have it explained

1. Open **Jira & PRs** in the sidebar and its **Pull requests** tab.
2. Open a pull request and choose **Explain**, beside its tabs. If there is something you want to understand above all,
   write it down first; the explanation then gives it room.
3. The overview comes first, and you can read it while the other chapters are being written. You may close the page: a
   notification says when the explanation is ready.

**A pull request that is not in the lists**, a merged one for example: paste its address from Bitbucket into the search of
the tab, or type `PROJECT/repository#12`. A merged pull request can be explained even when its branch was deleted, as long
as Bitbucket still has its commits.

Everything explained on this computer is listed at the foot of the tab under **Explained pull requests**.

## What is in it

| Chapter | What it tells |
|------|------|
| **Overview** | What changed and why on one page, each point as it was before and as it is now, the files with what each is for, and what is not certain |
| **What to know first** | The words of the domain, the technology and the project the change takes as known, each in a sentence, with more behind **More on it** |
| **How it runs** | One chapter a flow, four at most: what starts it, what goes in and comes out, and its steps on a line you walk along with the arrow keys. A step shows its code with a note on the lines worth stopping at; a step that changed can be seen as it is **Now**, as it was **Before**, or **Both** side by side |
| **Decisions and risks** | Why it was made this way, what the other way would have been and what the choice costs; what can go wrong and what the code does about it; and what an experienced developer would ask |
| **Check yourself** | Questions with an answer to choose or to write in your own words, which the model then judges, and small tasks to do on the code |

- **Ask at any place.** Under every chapter there is a box for a question. The answer takes the chapter and the step you
  are at into account and stays with it.
- **It remembers where you were.** Chapters you finished are ticked, and your answers stay.
- **From a line to the diff.** The arrow on a piece of code opens that line in the pull request's **Changes** tab.
- **For your colleagues.** **Save as a file** makes one HTML file with everything in it, which opens in any browser and
  runs no scripts.

## What you can rely on

- **The code is the repository's.** The model names a file and lines; the app reads them itself, from the branch or, for
  code that is gone, from the diff. A place that is not there is left out, and the overview says how many were.
- **Old and new are never mixed.** Every piece of code says which of the two it is.
- **A reason says where it is from**: the description, the Jira issue, the commits, the comments, or read from the code
  because nobody wrote it down.
- The texts are written by a model and can be wrong. **Not certain** in the overview names what it could not check.
- When new commits come after an explanation was written, the page says so and offers **Explain again**.

## Good to know

- It needs Bitbucket connected (Settings › Jira, Bitbucket & Office) and a model for the built-in agent. The explanation is
  written in the language the app is in.
- It takes some minutes and uses tokens as a chat does. Nothing is explained unless somebody asks for it.
- When the branch cannot be read, the explanation is written from the diff alone and says so.
- A chapter that could not be written is marked, and **Write this chapter** asks for that one alone.
- Nothing is sent to Bitbucket and no code is changed. Explanations stay on this computer, in
  `~/.ai-bridge/atlassian-explanations/`, the newest 200; **Delete this explanation** is in the page's ⋯ menu.
- On a paired device everything works except **Save as a file**.

Your own development can be explained too, before it has a pull request: [see here](../243-project_summary_and_explaining_your_own_change/en.md).

See also [reviews of pull requests](../219-review_results_that_hold_still/en.md).
