# Web search for the built-in agent

The built-in agent can search the web, not only fetch a page you already know the address of. Since
this release a search works the way LibreChat's does: the agent gets the results, the five pages
behind the top results are read, the passages that answer the question are picked out of them, and
the answer cites its sources with small chips you can hover and open. A chat that asks for
permissions shows you the exact query, and every service it may reach, before anything leaves your
machine.

## What a search does

1. **Search.** On **Automatic**, the default, no key is needed: the query goes to the free tier of
   Parallel, and if that fails or finds nothing to Exa, then TinyFish, then Firecrawl, then Tavily,
   until one has results. The result says so ("Exa has reached its free limit. These results are
   from TinyFish."), and a service that failed is asked last for the next 15 minutes. You can also
   choose one provider (Serper, Exa, Parallel, TinyFish, Firecrawl, Tavily or your own SearXNG);
   then only that one is asked, and after it the **fallback provider** if you chose one. With the
   agent's **news** option a news search runs beside it on Serper, TinyFish, Tavily, SearXNG and Exa
   with a key; Parallel and Exa without a key are asked to prefer news.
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

In a chat that asks for permissions, the card comes before any query is sent. It says **Search the
web? This query will be sent to Serper.** (and **…, and to Exa if needed.** when other services may
follow), shows the query in full and the date, country and news options, and then says in plain words
what happens: which provider searches and which ones follow, whether this computer or a service reads
the pages, which service ranks them, which of your keys are used and which providers use their shared
free tier — never a key itself. Your answers:

- **Allow once** sends this one search.
- **Allow web search with Serper for this chat** (**with these services** when the card names more
  than one) remembers this exact setup for the rest of the chat: the providers in their order, the
  reader, the ranker, the keyed services and the SearXNG address. Change any of them in Settings and
  the next search asks again.
- **Deny**, or type what you would rather do instead.

In **Bypass permissions**, the mode a new chat starts in, there is no card: the search runs at once,
its row in the chat shows the query, and opening the row shows which service answered.

Plan mode offers the search too, after the same approval. Delegated child tasks never get the tool.

## Settings

Settings › Tools & MCP servers › **Web search**:

- **Provider**: Automatic (no key; the free tiers of Parallel, Exa, TinyFish, Firecrawl and Tavily in
  turn), Serper (Google results, with a key; without one the fallback provider is used, or Automatic
  when there is none that can run: SearXNG needs its address), Exa, Parallel, TinyFish, Firecrawl or
  Tavily alone (each works without a key on its shared free tier), SearXNG (your own instance) or
  Off. Off removes the tool from the agent's list and from its instructions.
- **Fallback provider**: None, or any other provider, tried when the first fails or finds nothing.
  With Automatic it can be Serper or SearXNG, asked after the free services, but before one of them
  that failed in the last 15 minutes.
- **Page reading**: Built-in (this computer), Firecrawl, Tavily Extract, Serper Scrape, or Off (the
  snippets only).
- **Ranking**: Local (BM25), Jina, Cohere, or Off (the first passages of each page).
- **SearXNG address**: shown when SearXNG is the provider or the fallback. The instance must allow
  JSON output (`search.formats` in its `settings.yml`).
- **A key row for every service you chose**, write-only. Automatic adds none and asks its services
  without a key: one you saved for them earlier stays stored, and is sent only while its row is
  shown. A service that cannot work without its key (Serper, Jina, Cohere, and Firecrawl or Tavily
  Extract as the page reader) says so; until it has one, a reader or ranker falls back to the
  built-in one and Serper is skipped for the fallback provider, or for the free services when no
  fallback can run. Keys are stored per service in Windows Credential Manager
  (`ai-bridge/web-search/<service>`) on Windows, or in a file only you can read elsewhere, and the
  line under them says which. **Clear key** deletes one.
- **Test search** runs one fixed harmless search (`ai bridge test`) through every step, only when
  you click it, and reports where the results came from, how many there were, how many pages were
  read and any notes.

The choices are stored in `~/.ai-bridge/native-web-search.json`. It is global: a project cannot
change it, so repository files cannot redirect your searches. A file an older release wrote keeps
its provider and its keys. An install where nothing was ever chosen here has no such file: its
searches, which went to Exa until now, run on Automatic, also when you had saved an Exa key. Choose
Exa to keep asking only Exa, with that key. A file that cannot be read, or names something this
version does not know, means Off with a notice, and is not rewritten until you choose.

## Errors you may see

- **Exa has reached its free limit. Automatic in Settings › Tools & MCP servers › Web search asks other free
  services when one fails.** One free service was chosen alone and has no more searches for your
  network at the moment.
- **SearXNG needs its address in Settings › Tools & MCP servers › Web search.** SearXNG was chosen without one.
- **X is rate limited (HTTP 429).**, **X refused the request (HTTP 401).**, **X has no credits left
  (HTTP 402).**, **X failed (HTTP n).** The service is named, and a refusal ends in **check its key**
  only when a key was sent.
- **X did not answer in 15 seconds.**, **X could not be reached: the server's certificate was not
  accepted.** (or another cause, such as the host name or the address). Your network may keep the
  service out; Automatic goes on with the next one.
- **X answered more than N KiB; it was refused.** An answer over its limit is refused, never cut.
- **The web search settings changed after approval. Approve the search again.**

## Limits

- At most eight web results and five news results per search; five pages are read.
- A search answer is bounded to 15 seconds and 512 KiB, a reading service to 4 MiB, a ranking
  service to 8 seconds and 1 MiB, and a service that cannot be connected to within 5 seconds is
  given up; a page read directly follows `web_fetch`'s limits. Redirects of the
  services are not followed.
- What a free service allows without a key is its own decision and can change; TinyFish, for one,
  allowed a network 50 searches a day in December 2026, and does not describe searching without an
  account in its documentation. When one stops, Automatic goes on with the next.
- Providers and services are a closed list with fixed `https` addresses, except the SearXNG address
  you enter yourself. Keys go in headers, never in a URL, and one service's key never reaches
  another.
- The local ranker matches words, not meanings.
- A delegated child task cannot search.
