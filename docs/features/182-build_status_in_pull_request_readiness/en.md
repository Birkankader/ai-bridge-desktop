# Builds in a pull request's readiness, and fixing a failed one in a chat

A pull request's page on the Board (**Jira & PRs** in the session rail) says whether it can be merged with a row of gates from the branch to its target ([165](../165-pull_request_readiness_and_automatic_review/en.md)). That row now has a fifth gate, **Builds**: what your build servers (Jenkins, Bamboo, TeamCity, GitHub Actions runners and the like) reported to Bitbucket for the branch's latest commit. A failed build can be handed to a new chat that finds out why and makes it pass.

## The Builds gate

It sits between **Merge checks** and **Reviewers**.

| What the build servers reported | The gate says | What it does to the panel |
|------|------|------|
| Every build passed | **Passed: 2** | Lets the light through |
| A build failed | **Failed: 1 of 3** | Blocks: the headline reads *Not ready to merge*, and the gate opens by itself |
| A build still runs | **Running: 1 of 2** | Waits: the pull request is not ready until it ends |
| No build was reported for the commit | **None reported** | Lets the light through, as for a repository with no build server |
| Bitbucket gave no answer | **No answer** | Lets the light through, and the detail shows what came back |

A state Bitbucket did not have when this was written is shown in its own word and never counted as passed.

Click the gate for its detail: every build, the failed ones first, each with its name, its state, Bitbucket's description of it (for example "2 tests failed") and **Open the build**, which opens its page on the build server. Only a web address (`http://` or `https://`) is opened.

The builds are asked for when you open the pull request, with Bitbucket's documented build status address for a commit (`GET /rest/build-status/1.0/commits/{commit}`), at the same time as its merge check. A row in the pull request list shows no builds: it has only what was saved when the review ended, and a build's state changes too quickly for that to be worth showing.

When your repository has a merge check for successful builds, Bitbucket also names it under **Merge checks**, in its own words. The two gates say the same thing from two sides and are never added up.

## Fix a failed build in a chat

A failed build's detail has **Fix in a chat**. It opens the same dialog as fixing comments ([172](../172-fix_pull_request_comments_in_a_chat/en.md)), titled **Fix the failed builds in a chat**: pick a clone of the repository, let the app put it on the pull request's branch, and a new chat starts at once with the failed builds as its first message. Each build is written with its name, its page and Bitbucket's words for it, and the chat is asked to find out why it failed (from its page when it can reach it, or by running the same build or tests in the folder), fix the cause and run them again to show they pass.

Opened from the gate, only the failed builds are ticked; the pull request's comments are listed under them and can be ticked too. The **Fix in a chat** button beside the page's tabs lists the failed builds as well, ticked with the open comments. The chat commits, pushes and writes on Bitbucket nothing unless you ask.

## For the agent

The built-in agent's `bitbucket_pull_request` tool now answers with the builds of the pull request's latest commit too (`builds.values[]`, as Bitbucket gave them), so a chat can see which build failed without being told.

## Good to know

- Nothing about the builds is written anywhere: they are read from Bitbucket each time the page opens.
- The page does not follow a running build by itself. Open the pull request again to see how it ended.
