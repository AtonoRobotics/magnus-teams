# Web search is Magnus Teams' own SearXNG

**Choice.** `web_search` calls a SearXNG instance that runs on the server
for Magnus Teams alone:
- the container `magnus-teams-searxng`, image `searxng/searxng`
  2026.11.30-ac80ddb03;
- it listens on 127.0.0.1:8889 only, and its settings are in
  `~/.magnus-teams/searxng/settings.yml`;
- `magnus.toml` has `[web] search_url = "http://127.0.0.1:8889/search"`.

Brave, DuckDuckGo and Wikidata are turned off in it. Brave's results came
back as broken redirect links (`http:///go/v1/...`), and DuckDuckGo and
Wikidata refuse this server (captcha, access denied).

**Reason.**
- Production had no search service, so the model searched by opening
  Google in the browser. That browser never loaded an https page until
  test.511, so on 2026-11-30 Jillian's Ohio name check failed.
- SearXNG's JSON API is the one search service `web.rs` supports, so this
  needs no code.
- It costs nothing, needs no account and no key, and sends queries to the
  same engines the browser already opened. That makes no new promise about
  people's data.
- It is a separate instance from magnus-claude's (`magnus-production-searxng`
  on 8888): magnus-teams shares no service with magnus-claude.

On 2026-12-01 these queries each returned 20 results, all from Google, with
no engine refusing:
- "Ohio business name search"
- "etsy shop name availability"
- "how to make a logo for a small business"
- "Columbus Ohio weather"

If Google starts refusing this server, a paid API (Brave Search API or
Tavily) is the next step, and it needs the owner's account and key.
