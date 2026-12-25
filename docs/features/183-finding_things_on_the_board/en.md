# Finding things on the Board

The Board (**Jira & PRs** in the session rail; [155](../155-jira_issues_board/en.md), [165](../165-pull_request_readiness_and_automatic_review/en.md)) now keeps itself current when you come back to it, narrows what it shows as you type, and lets you go from card to card with the keyboard.

## It asks again when you come back

Switch to another program and back, or bring the window up again after minimizing it, and the Board asks Jira for the issues again, or Bitbucket for both pull request lists and the app for its reviews, on whichever tab is open. It does so only when the lists are older than half a minute, so a quick look at another window asks nothing. The cards and rows stay on screen while the new answer is on its way, and the Refresh button still asks at once.

## Filter the cards on the Issues tab

Beside the JQL field there is a **Filter cards** field. It narrows the cards already on the board as you type:

- It reads what a card holds: its key, summary, assignee, type, priority and status. Each word you type has to appear in one of them, in any order.
- Case and accents do not count, and a dotted or dotless I finds the other, so `islem` finds *İşlem kaydı* and `cafe` finds *Café*.
- Jira is not asked and nothing is saved: the JQL, the board and the saved queries stay as they are, and the filter is gone when you leave the Board.
- While it has text, the field says how many cards it kept, for example **3 of 8**. The lanes stay where they are, even one with no card left, and if no card matches, the board says so.

Press **/** anywhere on the Board (outside a text field and with no dialog open) to get to the field, and **Escape** in it, or its **×**, to empty it.

## Go from card to card with the keyboard

With the focus on a card (Tab to it, or click it and close its detail), the arrow keys move between cards:

| Key | Goes to |
|------|------|
| Up, Down | The card above or below in the same lane |
| Left, Right | The card at the same height in the nearest lane that has one (mirrored for a right-to-left language) |
| Home, End | The lane's first or last card |

Enter opens the card's detail as before, and the card's **⋯** move button is one Tab away. A key with Shift, Ctrl or Alt held is left alone.

## Search and order the pull requests

The Pull requests tab has a search field and an **Order** choice above its two lists.

- **Search** narrows both lists by what their rows show: the title, the repository (`PRJ/app`), the number (`#12`), both branches, the author and the reviewers, with the same rules as the card filter. Each list's count then says how many it kept (**2 of 3**), and a list the search empties says so. The review lane above keeps counting every pull request. **/** gets to the field and **Escape** empties it.
- **Order** is **Recently updated** (the latest change first, the default), **Waiting longest** (the one opened longest ago first) or **Lowest score first** (the agent's lowest score first, pull requests without a score after the rest). The order you choose is kept for the next visit, in this window's browser storage only.

## Where this lives

- The quick filter and the search: `webview/src/pages/BoardPage/boardFilter.ts`.
- The keys: `webview/src/pages/BoardPage/cardKeys.ts`.
- Asking again on return: `webview/src/pages/BoardPage/useRefreshOnReturn.ts`.

Nothing changed in the core: the requests are the ones the Board already made.
