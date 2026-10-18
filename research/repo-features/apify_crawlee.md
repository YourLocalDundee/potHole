# apify/crawlee

https://github.com/apify/crawlee · TypeScript (Node 22.13+) · Apache-2.0 · last commit 2026-10-14

A Node scraping and browser automation library from Apify, with one interface for plain HTTP and real-browser crawling.

## Features in the README
- **One interface** for HTTP and headless browser crawling.
- **Persistent URL queue** (breadth or depth first).
- **Storage** for tables and files, saved in `./storage` by default.
- **Scaling.** Speeds up or slows down with the machine's free resources.
- **Proxy rotation and sessions.**
- **Hooks, routing, error handling and retries.**
- **CLI and Docker.** A CLI to start a project and ready-to-deploy Dockerfiles.
- **HTTP crawling.** HTTP2, Cheerio or JSDOM parsers, and JSON APIs.
- **Real-browser crawling.** Rendering and screenshots, headless or with a window, Playwright or Puppeteer, Chrome/Firefox/WebKit.
- **Bot-check evasion by default.** The README says crawlers "fly under the radar" of bot protections, with browser-like headers, copied TLS fingerprints and human-like browser fingerprints.
- **Runs on the Apify cloud platform** (CanaData's Leafly scraper uses an Apify actor).

## Features found only in the code
- **Packages.** basic, http, cheerio, browser, playwright, puppeteer and Stagehand crawlers, a browser pool, a file storage backend, HTTP clients, OpenTelemetry tracing, and project templates.
- **Stagehand crawler.** AI-driven pages: `page.act()` in plain English, `page.extract()` with a Zod schema, `page.observe()`. It needs an OpenAI, Anthropic or Google key, or a Browserbase key.
- **Storage details.** Request de-duplication cache, request list + queue working together, batched adds, key-value store, datasets, storage stats.
- **Recoverable state** that survives restarts, and system info for autoscaling.

## What matters for potHole
- **The Node equivalent of Scrapy.** potHole's ingest is TypeScript, so this is the drop-in if `politeFetch` grows into a full crawler with a persistent queue and resume.
