"""MkDocs hook: search-engine and answer-engine metadata, built from the docs.

Four things, each of which used to be written by hand and drifted:

- config.extra.version: the release from Cargo.toml, for the home page's
  structured data. It said 0.15.2 for seventeen releases.
- page.update_date: the date of the last commit to the page's source, so the
  sitemap's <lastmod> says when a page changed rather than when the site was
  last built. Without git (a tarball build) it keeps MkDocs' build date.
- page.meta["at_jsonld"]: one schema.org block per page, printed by
  overrides/main.html. BlogPosting for posts, TechArticle for docs pages,
  SoftwareApplication, WebSite and FAQPage for the home page. The FAQ comes
  from config.extra.faq, the same list the home page shows, so the two match.
- llms.txt and llms-full.txt (https://llmstxt.org): the page list, in nav
  order with each page's description, and every page's markdown in one file.
  AI assistants read these instead of crawling the HTML.
"""

import datetime
import html
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
_pages = {}  # src_uri -> (title, url, description, markdown, published date or "")
_nav = []  # [(section title or None, [src_uri, ...])]


def on_config(config):
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text())
    config["extra"]["version"] = cargo["workspace"]["package"]["version"]
    for item in config["extra"].get("faq", []):
        item["html"] = re.sub(r"`([^`]+)`", r"<code>\1</code>", html.escape(item["a"]))
        item["a"] = item["a"].replace("`", "")
    _pages.clear()
    _nav.clear()
    return config


def on_nav(nav, config, files):
    def pages_in(items):
        out = []
        for item in items:
            if getattr(item, "is_page", False):
                out.append(item.file.src_uri)
            elif getattr(item, "children", None):
                out.extend(pages_in(item.children))
        return out

    loose = []
    for item in nav.items:
        if getattr(item, "is_section", False):
            _nav.append((item.title, pages_in(item.children)))
        elif getattr(item, "is_page", False):
            loose.append(item.file.src_uri)
    if loose:
        _nav.insert(0, (None, loose))
    return nav


def _git_date(path):
    try:
        out = subprocess.run(
            ["git", "log", "-1", "--format=%cs", "--", str(path)],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        ).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return None
    return out or None


def _iso(value):
    """A front-matter date in any of the forms the blog plugin leaves, as YYYY-MM-DD."""
    if isinstance(value, dict):
        value = value.get("created")
    if isinstance(value, (datetime.date, datetime.datetime)):
        return value.strftime("%Y-%m-%d")
    if isinstance(value, str) and len(value) >= 10:
        return value[:10]
    return None


def on_page_markdown(markdown, page, config, files):
    changed = _git_date(page.file.abs_src_path)
    if changed:
        page.update_date = changed
    return markdown


def on_page_context(context, page, config, nav):
    site = config["site_url"]
    extra = config["extra"]
    meta = page.meta
    title = meta.get("title") or page.title
    description = meta.get("description") or config["site_description"]
    url = page.canonical_url or site
    author = {
        "@type": "Person",
        "name": config["site_author"],
        "url": extra["author_url"],
    }
    image = site + "assets/social-card.png"
    blocks = []

    if page.is_homepage:
        blocks.append(
            {
                "@context": "https://schema.org",
                "@type": "SoftwareApplication",
                "name": config["site_name"],
                "alternateName": "htop for local coding agents",
                "url": site,
                "description": description,
                "applicationCategory": "DeveloperApplication",
                "operatingSystem": "macOS, Linux",
                "softwareVersion": extra["version"],
                "license": "https://opensource.org/licenses/MIT",
                "isAccessibleForFree": True,
                "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
                "downloadUrl": config["repo_url"] + "/releases",
                "installUrl": site + "getting-started/",
                "releaseNotes": site + "changelog/",
                "screenshot": site + "demo.gif",
                "author": author,
                "sameAs": [config["repo_url"], "https://crates.io/crates/agent-top"],
                "featureList": extra["features"],
            }
        )
        blocks.append(
            {
                "@context": "https://schema.org",
                "@type": "WebSite",
                "name": config["site_name"],
                "url": site,
                "description": config["site_description"],
            }
        )
        blocks.append(
            {
                "@context": "https://schema.org",
                "@type": "FAQPage",
                "mainEntity": [
                    {
                        "@type": "Question",
                        "name": item["q"],
                        "acceptedAnswer": {"@type": "Answer", "text": item["a"]},
                    }
                    for item in extra["faq"]
                ],
            }
        )
    else:
        is_post = page.file.src_uri.startswith("blog/posts/")
        block = {
            "@context": "https://schema.org",
            "@type": "BlogPosting" if is_post else "TechArticle",
            "headline": title,
            "description": description,
            "url": url,
            "image": image,
            "author": author,
            "dateModified": page.update_date,
            "isPartOf": {"@type": "WebSite", "name": config["site_name"], "url": site},
            "about": {
                "@type": "SoftwareApplication",
                "name": config["site_name"],
                "url": site,
            },
        }
        if is_post:
            published = _iso(meta.get("date"))
            if published:
                block["datePublished"] = published
                meta["at_published"] = published
        blocks.append(block)

    meta["at_jsonld"] = blocks
    _pages[page.file.src_uri] = (
        title,
        url,
        description,
        page.markdown or "",
        meta.get("at_published") or "",
    )
    return context


def on_post_build(config):
    extra = config["extra"]
    site = config["site_url"]
    short = ["# " + config["site_name"], "", "> " + extra["llms_summary"], ""]
    short += [extra["llms_details"], ""]
    full = list(short)

    def entry(src):
        title, url, description, _, _ = _pages[src]
        return f"- [{title}]({url}): {description}"

    def body(src):
        _, url, _, markdown, _ = _pages[src]
        return ["", "---", "", f"Source: {url}", "", markdown.strip(), ""]

    done = set()
    if "index.md" in _pages:
        if _nav and _nav[0][0] is None:
            _nav[0][1].insert(0, "index.md")
        else:
            _nav.insert(0, (None, ["index.md"]))
    for section, srcs in _nav:
        srcs = [s for s in srcs if s in _pages and not s.startswith("blog/")]
        srcs = [s for s in srcs if s not in done]
        done.update(srcs)
        if not srcs:
            continue
        short += ["## " + (section or "Start here"), ""]
        short += [entry(s) for s in srcs]
        short.append("")
        for s in srcs:
            full += body(s)

    posts = sorted(
        (s for s in _pages if s.startswith("blog/posts/")),
        key=lambda s: _pages[s][4],
        reverse=True,
    )
    if posts:
        short += ["## Blog", ""] + [entry(s) for s in posts] + [""]
        for s in posts:
            full += body(s)

    short += [
        "## Optional",
        "",
        f"- [Every page in one file]({site}llms-full.txt): the markdown of each page above",
        f"- [README]({config['repo_url'].replace('github.com', 'raw.githubusercontent.com')}/main/README.md)",
        "",
    ]
    out = Path(config["site_dir"])
    (out / "llms.txt").write_text("\n".join(short))
    (out / "llms-full.txt").write_text("\n".join(full))
