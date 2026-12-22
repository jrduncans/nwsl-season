# The server answers only paths from a fixed list

Superseded on December 21, 2026: there is no server now, and
[the site is files](../../publisher/README.md). Files have no other paths, and can't
read a query string, so the first and third decisions hold by themselves. State still
lives after `#`, version hashes are still in file names, and a shared link still
reproduces the chart. What changed is that an old hash gets no redirect: its file
[stays for 24 hours](../../publisher/README.md#publishing) instead. The rest is as it was
decided for the Go server.

Crawlers were multiplying origin work: any query string produced its own cache
entry, and any path prefix under the mount path rendered a page, so a relative
link resolved against the wrong page led to endless duplicates
([#309](https://github.com/jrduncans/nwsl-season/issues/309)). We decided:

- **The server answers only paths from a fixed list.** Routes name every page;
  the mount path is the path of `NWSL_PUBLIC_URL` and no other prefix is
  accepted. Unknown paths get a 404, cached at the edge for a few minutes and
  tagged so a data invalidation clears them. Stage-less season URLs and
  `/history` are gone.
- **State that changes a chart lives after `#`.** The fragment never reaches the
  server, so Explore choices and scenario assumptions in links add no requests.
- **No route reads a query string.** Cloudflare empties the query string of
  requests before the cache, so a request with any query uses the same cache
  entry as the one without it, and no response depends on a query string.
  Scenarios run in the visitor's browser using the WebAssembly season engine
  and versioned data files.
- **Version hashes live in file names**, not in query strings
  (`/static/site.<hash>.css`, `/explore/data/all.<hash>.json`). A page cached
  before a deploy or sync may link an old hash, so an old hash gets a short
  cacheable redirect to the current file rather than a 404.
- **A shared link reproduces the chart the sender saw**, leaving out default
  choices. Links needn't keep working long term, so an old URL format can be
  dropped when it changes.

**Why:** bot traffic can't multiply origin work, by construction: the number
of URLs the origin answers is bounded by the list of paths, whatever links a
crawler finds or makes up.
