# SnarlsBarkely/JaneScraper

https://github.com/SnarlsBarkely/JaneScraper · Java (only a compiled .jar, .exe and geckodriver are committed, no source) · last commit 2020-10-02

A Windows desktop tool that dumps every product of one Jane (iheartjane) store to a text file.

## Features in the README
- **Store ID input.** Takes a Jane store ID and an output path from a small form with a "Get Scrapin!" button.
- **Text output.** Writes every item, one per line, to a text file.
- **Finding a store ID.** Explains how to get the ID with browser dev tools: look for `api.iheartjane.com/v1/stores/<id>/embed.js`.
- **Runtime.** Needs Java 1.7+, and is launched with `JaneScraper.bat`.

## Features found only in the repo contents
- **Bundled Firefox driver.** It ships `geckodriver.exe`, so it drives Firefox with Selenium instead of calling an API.
- **No source code** is in the repo, so nothing else can be read from it.
