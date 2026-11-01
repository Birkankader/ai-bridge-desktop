# Web search for the built-in agent

The built-in agent can now search the web, not only fetch a page you already know the address of.
Every search still shows you the exact query before it leaves your machine.

## What the agent gets

`web_search` takes one query of 1–400 characters and nothing else. The model is told what the tool
is for and which year it is, so it uses the search for recent facts, versions and events instead of
guessing. What comes back is at most eight results, each with its title, link, short text and, when
the provider knows it, a publication date. The text is shown to the model as untrusted web content,
the same wrapper `web_fetch` uses: a page can describe something, but it cannot change the agent's
rules, authority or approvals.

Searching needs no setup on a clean install. The default provider is **Exa**, and without a key it
uses the shared free tier, which has limits. If you have a key, add it and the search will use it.

## The approval card

Before any query is sent, the card says **Search the web? This query will be sent to Exa.** (or
Tavily), shows the query in full, and says whether a key is used — never the key itself. Your
answers:

- **Allow once** sends this one query.
- **Allow web search with Exa for this chat** remembers this provider for the rest of the chat. If
  you switch provider in Settings, the next search asks again, because it is going somewhere else.
- **Deny**, or type what you would rather do instead.

There is no command-prefix rule for a search and no fallback: a rate-limited or refused search says
so and waits for you. Nothing is sent to a second provider behind your back.

Plan mode offers the search too, after the same approval. Reading the web changes nothing on your
computer, and a plan is often exactly where research matters. Every write is still refused in plan
mode. Delegated child tasks never get the tool.

## Settings

Settings › Agents & models › **Web search** has three things:

- **Provider**: Exa, Tavily or Off. A missing settings file means Exa; choosing Off removes the tool
  from the agent's list and from its instructions. A settings file that cannot be read also means
  Off, with a notice, and is not rewritten until you choose a provider.
- **API key** (optional): per provider, write-only. Where it is stored is stated under the field —
  Windows Credential Manager on Windows, or a file only you can read elsewhere. **Clear key** deletes
  it.
- **Test search**: sends one fixed harmless query (`ai bridge test`) only when you click it, and
  reports how many results came back or the error.

The provider choice is stored in `~/.ai-bridge/native-web-search.json`. It is global: a project
cannot change it, so repository files cannot redirect your searches.

## Errors you may see

- **Web search is rate limited. Add a key or switch provider in Settings › Agents & models.** The
  shared free tier is busy or out of quota.
- **The web search provider refused the key.** The saved key is not accepted for this provider.
- **Web search failed (HTTP n).** The provider answered an error; the status is named.
- A timeout after 25 seconds, or a connection failure, is reported in words.

## Limits

- Text results only; the tool does not open the pages or follow redirects.
- At most eight results per search, each text capped at 1500 characters.
- A response over 256 KiB is refused rather than truncated.
- Only the two named providers; there is no custom endpoint or user-supplied URL, and no automatic
  fallback between them.
- A delegated child task cannot search.
