"""The link-preview image, docs/assets/social-card.png (1200 x 630).

Shown when a page of agenttop.dev is shared on X, LinkedIn, Slack or in a chat.
It is drawn from the HTML below with the site's own logo, fonts and colours,
so a change of logo or wording is an edit here and one command:

    uv run --with playwright python docs/social-card.py

Playwright's bundled Chromium is used; set CHROME to a browser's path to use
another, for example CHROME="/Applications/Brave Browser.app/Contents/MacOS/Brave Browser".
"""

import os
from pathlib import Path

from playwright.sync_api import sync_playwright

DOCS = Path(__file__).resolve().parent
ASSETS = DOCS / "assets"
OUT = ASSETS / "social-card.png"

# The logo's three paths, as in docs/assets/logo.svg.
LOGO = (ASSETS / "logo.svg").read_text()
LOGO = LOGO[LOGO.index(">") + 1 : LOGO.rindex("</svg>")]

HTML = f"""<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
@font-face {{ font-family: Geist; src: url("{(ASSETS / "fonts/Geist.woff2").as_uri()}"); font-weight: 100 900; }}
@font-face {{ font-family: "JetBrains Mono"; src: url("{(ASSETS / "fonts/JetBrainsMono.woff2").as_uri()}"); font-weight: 100 800; }}
html, body {{ margin: 0; }}
.card {{ position: relative; overflow: hidden; width: 1200px; height: 630px; box-sizing: border-box;
  padding: 84px 88px; background: #12141a; color: #eef0f2; font-family: Geist, sans-serif; }}
.rings {{ position: absolute; right: -170px; top: 50%; width: 720px; height: 720px; margin-top: -360px; }}
.rings circle {{ fill: none; stroke: #2b2f3a; stroke-width: 1.5; stroke-dasharray: 3 7; }}
.rings .dot {{ fill: #2453e0; stroke: none; }}
.rings .dot.orphan {{ fill: #e5484d; }}
.mark {{ position: absolute; right: 90px; top: 50%; width: 200px; height: 200px; margin-top: -100px; fill: #eef0f2; }}
.brand {{ font-size: 76px; font-weight: 600; letter-spacing: -.035em; }}
h1 {{ margin: 54px 0 0; max-width: 640px; font-size: 52px; line-height: 1.08; font-weight: 500; letter-spacing: -.025em; }}
p {{ margin: 26px 0 0; max-width: 600px; font: 22px/1.5 "JetBrains Mono", monospace; color: #9db2ee; }}
.url {{ position: absolute; left: 88px; bottom: 64px; font: 22px "JetBrains Mono", monospace; color: #7a8090; }}
.bar {{ position: absolute; left: 0; right: 0; bottom: 0; height: 10px; background: #2453e0; }}
</style></head><body>
<div class="card">
  <svg class="rings" viewBox="0 0 720 720">
    <circle cx="360" cy="360" r="150"/><circle cx="360" cy="360" r="250"/><circle cx="360" cy="360" r="350"/>
    <circle class="dot" cx="360" cy="110" r="9"/><circle class="dot" cx="610" cy="360" r="9"/>
    <circle class="dot" cx="183" cy="537" r="9"/><circle class="dot orphan" cx="130" cy="270" r="9"/>
  </svg>
  <svg class="mark" viewBox="92 92 840 840">{LOGO}</svg>
  <div class="brand">agent-top</div>
  <h1>htop for the coding agents on your machine.</h1>
  <p>Claude Code, Codex, Gemini CLI, OpenCode and Kodelet: state, tokens, cost and MCP servers in one view.</p>
  <div class="url">agenttop.dev</div>
  <div class="bar"></div>
</div>
</body></html>"""


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.environ.get("CHROME") or None)
        page = browser.new_page(viewport={"width": 1200, "height": 630})
        page.set_content(HTML)
        page.evaluate("document.fonts.ready")
        page.locator(".card").screenshot(path=str(OUT))
        browser.close()
    print(f"wrote {OUT.relative_to(DOCS.parent)}")


if __name__ == "__main__":
    main()
