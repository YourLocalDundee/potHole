# scrapy/scrapy

https://github.com/scrapy/scrapy · Python 3.11+ · BSD-3 · last commit 2026-10-14

The standard Python framework for crawling websites and extracting structured data, maintained by Zyte.

## Features in the README
- **Web scraping framework** for structured data. Cross-platform, Python 3.11+.
- **Install with pip.** Documentation and a contributing guide are linked.

## Features found only in the code
- **Spider types.** Basic, CrawlSpider (follow link rules), XML/CSV feed spiders, sitemap spider.
- **Commands.** startproject, genspider, crawl, runspider, shell (interactive), fetch, view (open the page as Scrapy sees it), parse, check (spider contracts), list, bench, settings, edit, genrequest.
- **Downloader middlewares.**
  - Obeying robots.txt.
  - Retry, redirect and download timeout.
  - HTTP cache.
  - User-Agent and default headers.
  - Cookies, HTTP auth, proxy and compression.
  - Offsite filtering and download stats.
  - JSON validation (raise when a JSON response isn't valid JSON).
- **AutoThrottle.** Adjusts request speed to how fast the site answers.
- **Extensions.**
  - Feed export to JSON, JSON lines, CSV or XML, with post-processing such as gzip.
  - Close the spider after N items, pages, errors or time.
  - Memory usage limits and log/stat counters.
  - Periodic log and event loop lag warnings.
  - Saving spider state between runs.
  - Stats by email.
  - Telnet console and a remote-control HTTP endpoint.
- **Spider middlewares.** Depth limit, HTTP error filtering, referer policy, URL length limit, carrying chosen `meta` keys to follow-up requests.
- **Duplicate request filter,** disk or memory request queues (pause and resume a crawl), and priority queues per domain.
- **Item pipelines** for downloading files and images.
- **Item loaders** with input/output processors, and CSS/XPath selectors.
- **Signals and stats collection** for every stage. Add-ons system.
- **Spider contracts** (testable expectations written in a callback's docstring).

## What matters for potHole
- **If potHole's ingest moves to Python,** Scrapy already provides what `politeFetch` does by hand: robots.txt, AutoThrottle, retries, an HTTP cache, and resume after a crash. The pisspricer repo used it for its store scrapers.
- **"Close after N errors" and the stats** would be useful for the scheduled menu refresh.
