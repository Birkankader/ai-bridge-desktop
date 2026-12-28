# Jira and Bitbucket connections

The first part of the Jira and Bitbucket board: the app connects to your **Jira Data Center** and
**Bitbucket Data Center** servers and knows which of your project folders are clones of a
Bitbucket repository. The board itself (**Jira & PRs** in the session rail: your open issues,
starting a chat from an issue, opening and reviewing pull requests) comes in the next parts and uses
these connections.

## Where

**Settings › Jira, Bitbucket & Office**, also from the command palette (Ctrl+K). Each has a box:

- **Jira**: the server's address and a personal access token.
- **Bitbucket**: the same for Bitbucket, and whether AI Bridge reviews your open pull requests by itself.
  With an address set, the box ends with the closed line **Projects with a clone**: open it to see which
  of your project folders are clones from this server, and of which repository (`PROJECT/repo`).
- **Confluence**: the same for Confluence, where [changelogs](../235-changelog/en.md) are sent.

## Connecting

1. Type the server's address, with its context path if it has one (`https://example.com/jira`).
   It is saved when you leave the field. In a build made for an organization (`AI_BRIDGE_ORG_JIRA_URL`,
   `AI_BRIDGE_ORG_BITBUCKET_URL`, `AI_BRIDGE_ORG_CONFLUENCE_URL`, see "Organization builds" in `AGENTS.md`), the
   address is that organization's server until you type one, so a new install there needs only the tokens.
2. Make a personal access token and paste it:
   - Jira: your profile › **Personal Access Tokens**.
   - Bitbucket: **Manage account › HTTP access tokens**. Read access to the repositories is enough
     for the test; opening pull requests and reviewing later needs write access.
   - Confluence: your profile picture › **Personal Access Tokens**.
3. Click **Test connection** beside the token. It saves a token you just pasted, then asks the
   server about itself and about the user the token belongs to, and shows
   `Connected as <your name> · Jira <version>`. A failure says why in words: the
   token was refused (401), it lacks a permission (403), there is no REST API at the address
   (404), the address leads to a sign-in page or a proxy, the certificate is not trusted, the host
   cannot be found, or the server does not answer.

**Clear** removes the token. Emptying the address forgets the server: the file keeps `"url": null`,
so the organization's address does not come back, and the board's saved choices wait for the next address.

## Where things are kept

- The addresses are in `~/.ai-bridge/atlassian.json`. A project is never read.
- On Windows each token is in Windows Credential Manager under `ai-bridge/atlassian/jira` and
  `ai-bridge/atlassian/bitbucket`, and the file holds no token. Elsewhere the token is in the file
  (mode 0600 on Unix). The app never shows a stored token again.
- A token goes only to the server it was saved for, as `Authorization: Bearer`, and is dropped on a
  redirect to another host. No error message carries it.
- If `atlassian.json` cannot be read, nothing is connected and a notice says so; the file is left
  as it is until you save an address.

## A company certificate authority

The app trusts the certificates Windows trusts. If your servers use the company's own
certificate authority, it must be in the Windows certificate store (it usually already is on a
company computer).

## How it talks to the servers

There is no official command-line tool for Bitbucket Data Center, and Atlassian's `acli` serves
Jira Cloud only. The app therefore uses each product's **documented REST API**: Jira
`/rest/api/2/serverInfo` and `/rest/api/2/myself`; Bitbucket `/rest/api/1.0/application-properties`,
`/rest/api/1.0/dashboard/pull-requests` (which needs a valid token) and `/rest/api/1.0/users`. The
user name Bitbucket puts in its `X-AUSERNAME` answer header is used to find the token's user; when a
server does not send it, the test still succeeds without a name. What the servers answer reaches
the page as they sent it.

A folder's repository is read from `git remote -v` (`origin` first), never from the network. A
remote belongs to the server when it is `https://<server>/scm/<PROJECT>/<repo>.git` (same host, port
and context path) or `ssh://git@<server host>[:port]/<PROJECT>/<repo>.git`. The project key is
compared without case: Bitbucket's clone addresses spell it in lower case (`/scm/prj/app.git`). A
server often has another address than the one you typed: its SSH clone address may be an IP address
(`ssh://git@192.0.2.10:7999/prj/app.git`), and that is what its Clone button shows. So when no
remote is on the typed address, the app asks the server once, with the token, for one repository's
clone links and also takes remotes on the addresses those links use (kept for ten minutes); and a
remote on an IP address that the server's host name resolves to counts too. The remote's address is
not sent to the page, since it may carry a user name. With a token, the server's own description of
that repository rides along.

## The agent's tools

A connected product also gives every built-in chat tools that read and change it with the same
connection: issues, comments, transitions and worklogs on Jira; pull requests, their comments and
your verdict on Bitbucket. Each change asks on a card first. The list and the rules are in
[Scheduled tasks](../158-scheduled_tasks/en.md#jira-and-bitbucket-tools-for-the-built-in-agent); the
code is `atlassian/agent_tools.rs` (reads) and `atlassian/agent_changes.rs` (changes).

MCP servers always leave room for all of these tools (`Reserve::later` in `native/mcp/mod.rs`), so
connecting a product never pushes a chat past the tool limits: a server that would not fit is left
out of the turn with a notice, as before.

## Messages

`GET_ATLASSIAN_CONNECTIONS`, `UPDATE_ATLASSIAN_CONNECTION`, `SET_ATLASSIAN_TOKEN`,
`TEST_ATLASSIAN_CONNECTION`, `GET_BITBUCKET_REPOSITORY` (`webview/src/shared/message-type.ts`);
core in `desktop/crates/ai-bridge-core/src/atlassian/`, handlers in `handlers/atlassian.rs`.

## Not yet

- Jira Cloud and Bitbucket Cloud (another address shape and e-mail plus API token sign-in).
- A remote on a host name of its own (an alias from `~/.ssh/config`, say) that neither the server's
  clone links nor its IP address show.
- Checked only against a local fake server; not yet against a real Data Center server.
