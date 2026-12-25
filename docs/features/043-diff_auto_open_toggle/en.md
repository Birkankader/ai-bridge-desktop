# Keeping the diff from opening on its own

Every time Claude asked to edit a file, a diff window opened along with it. There was no way to turn that off.

There were diff settings, but all of them were about **where** it opens. The IDE's diff viewer or our own diff page, a new tab or an overlay. Whichever value you picked, a window still appeared.

That is convenient if you decide by reading the diff. If you decide by reading the approval prompt, it was just one more window to close every time.

From this release you can **choose whether it opens by itself.**

## Where to turn it off

**Settings → Permissions → Open the diff automatically.**

It stands among the settings that decide what asks you. The two rows below it in the picture said where the diff opens. They are gone: the desktop app has one review, and it opens over the chat.

![The Diff View settings section. Open the diff automatically is at the top, with Review edits in and Open the built-in viewer as below it](./assets/diff-view-settings.png)

*The setting in the release that brought it, when it had a section of its own.*

## What happens when it is off

The approval prompt goes up and stops there. No diff window opens.

![A screen showing only the approval prompt. It asks Write to cart.js? with Yes and No options, and there is no diff window](./assets/prompt-without-diff.png)

*The file name `cart.js` is still a link. Click it and the diff opens then.*

**You do not lose sight of the change.** The file name in the approval prompt stays a link, and clicking it opens the diff. It just does not come to you — you go to it when you want it.

The proposed change is stored either way. So you can leave the prompt sitting for a while and the click still opens the same diff.

## It is on by default

The behaviour you have been using is the default. Updating will not suddenly stop your diffs from appearing.

## When this setting applies

When Claude **asks permission to edit a file.**

If you work in `Edit automatically` or `Bypass permissions` rather than `Ask before edits`, Claude never asks, so no diff was opening in the first place and this setting has nothing to do with it. A chat on the built-in agent does not need it either: its approval card shows the change itself.

The same goes for work that does not edit files — running a command, reading a file. There is no change to show, so then as now you only get the prompt.

Related: [#349](https://github.com/Swttch/swttch/issues/349)
