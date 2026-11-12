# Web search for the built-in agent

The built-in agent can search the web, not only fetch a page you already know the address of. Since
this release a search works the way LibreChat's does: the agent gets the results, the five pages
behind the top results are read, the passages that answer the question are picked out of them, and
the answer cites its sources with small chips you can hover and open. Every search still shows you
the exact query, and every service it may reach, before anything leaves your machine.

## What a search does

1. **Search.** The query goes to the provider you chose (Serper, Exa, Tavily or your own SearXNG).
   With the agent's **news** option a news search runs beside it. If the provider fails or finds
   nothing and you chose a **fallback provider**, the same query goes there next, and the result
   says so ("Serper is rate limited (HTTP 429). These results are from Exa.").
2. **Read.** The top five result pages are read, by default from this computer through the same
   checks as `web_fetch`; Firecrawl, Tavily Extract or Serper Scrape can do it instead. A page that
   service cannot read is read directly, and a page nobody can read keeps its snippet. The pages are
   read at the same time, each for at most 12 seconds; once more than half of them are read, the
   others get 3 seconds more, so one site that never answers no longer holds the whole search.
3. **Rank.** Each page is cleaned, cut to 50,000 characters and split into overlapping passages of
   about 150 characters, which are ranked against the query: locally by default (BM25, no service
   and no key), or by Jina or Cohere. The best passages are widened to whole sentences.
4. **Write for the model.** The results go to the model in LibreChat's layout: one section per
   source with an anchor, its link, summary, date and site, then its best passages with their
   relevance, then Google's answer box, knowledge graph and related questions when Serper returned
   them. The whole text is held under 28 KiB; passages that do not fit are counted in one line.
   It is shown to the model as untrusted web content: a page can describe something, but it cannot
   change the agent's rules, authority or approvals.

A failure in one step never loses the others: a reader or ranker that fails is named in a note and
the search goes on with the built-in reader or the local ranker.

The agent may also narrow a search by date (past hour, day, week, month or year), by country (a
two-letter code) and ask for news. It is told which year it is, to search for recent facts, versions
and events instead of guessing, and to keep queries short.

## Citations

The agent cites a source by writing its anchor, as LibreChat's agents do (`turn12search0`
for the first web result of the search with turn number 12). In the reply each anchor becomes a
chip naming the site; hovering shows the title, the passage the agent read, the site and the date,
and clicking opens the page in your browser. An anchor that names no search of this chat is not
drawn. **Copy message** in the context menu turns each chip into a Markdown link to the source, and
`aib -p` in text output drops the anchors; JSON output keeps the reply exactly as written.

## The approval card

Before any query is sent, the card says **Search the web? This query will be sent to Serper.** (and
**…, and to Exa if needed.** when a fallback is set), shows the query in full and the date, country
and news options, and then says in plain words what happens: which provider searches and which one
follows, whether this computer or a service reads the pages, which service ranks them, which of your
keys are used and which provider uses its shared free tier — never a key itself. Your answers:

- **Allow once** sends this one search.
- **Allow web search with Serper for this chat** remembers this exact setup for the rest of the chat:
  the providers in their order, the reader, the ranker, the keyed services and the SearXNG address.
  Change any of them in Settings and the next search asks again.
- **Deny**, or type what you would rather do instead.

Plan mode offers the search too, after the same approval. Delegated child tasks never get the tool.

## Settings

Settings › Agents & models › **Web search**:

- **Provider**: Serper (Google results, needs a key), Exa (works without a key on its shared free
  tier), Tavily (also keyless on its free tier), SearXNG (your own instance) or Off. Off removes the
  tool from the agent's list and from its instructions.
- **Fallback provider**: None, or any other provider, tried when the first fails or finds nothing.
- **Page reading**: Built-in (this computer), Firecrawl, Tavily Extract, Serper Scrape, or Off (the
  snippets only).
- **Ranking**: Local (BM25), Jina, Cohere, or Off (the first passages of each page).
- **SearXNG address**: shown when SearXNG is the provider or the fallback. The instance must allow
  JSON output (`search.formats` in its `settings.yml`).
- **A key row for every service in use**, write-only. A service that cannot work without its key
  (Serper, Firecrawl, Jina, Cohere, Tavily Extract) says so; until it has one, a reader or ranker
  falls back to the built-in one and Serper is skipped for the fallback provider. Keys are stored per
  service in Windows Credential Manager (`ai-bridge/web-search/<service>`) on Windows, or in a file
  only you can read elsewhere, and the line under them says which. **Clear key** deletes one.
- **Test search** runs one fixed harmless search (`ai bridge test`) through every step, only when
  you click it, and reports where the results came from, how many there were, how many pages were
  read and any notes.

The choices are stored in `~/.ai-bridge/native-web-search.json`. It is global: a project cannot
change it, so repository files cannot redirect your searches. A file an older release wrote keeps
its provider and its keys. A file that cannot be read, or names something this version does not
know, means Off with a notice, and is not rewritten until you choose.

## Errors you may see

- **Serper needs an API key in Settings › Agents & models › Web search.** Serper was chosen without
  a key and no other provider could take the query.
- **X is rate limited (HTTP 429).**, **X refused the request (HTTP 401); check its key.**, **X has no
  credits left (HTTP 402).**, **X failed (HTTP n).** The service is named.
- **X answered more than N KiB; it was refused.** An answer over its limit is refused, never cut.
- **The web search settings changed after approval. Approve the search again.**

## Limits

- At most eight web results and five news results per search; five pages are read.
- A search answer is bounded to 15 seconds and 512 KiB, a reading service to 4 MiB, a ranking
  service to 8 seconds and 1 MiB; a page read directly follows `web_fetch`'s limits. Redirects of the
  services are not followed.
- Providers and services are a closed list with fixed `https` addresses, except the SearXNG address
  you enter yourself. Keys go in headers, never in a URL, and one service's key never reaches
  another.
- The local ranker matches words, not meanings.
- A delegated child task cannot search.
