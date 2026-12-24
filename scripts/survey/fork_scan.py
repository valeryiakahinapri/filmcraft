#!/usr/bin/env python3
"""Enumerate storytold/filmcraft forks and classify the interesting ones.

Usage:
    python3 fork_scan.py [--divergence]      # --divergence also asks the compare API
                                             # for each candidate that looks non-mirror

Method (see .agents/kb-upstream-fork-survey.md): repository search only sees forks with
`fork:true`; sort by stars for quality and `updated` for activity; the compare API
(`/repos/OWNER/REPO/compare/STORYTOLD:main...OWNER:BRANCH`) reports ahead/behind counts that
tell a real fork from a re-hosted mirror. API counts are advisory — for exact numbers use a
bare clone, never the compare API.
"""
import json
import re
import sys
import os

sys.path.insert(0, os.path.dirname(__file__))
from gh_api import api

OUT = "/tmp/forks"
os.makedirs(OUT, exist_ok=True)


def classify(r):
    hay = ((r.get("description") or "") + " " + " ".join(r.get("topics", []))).lower()
    tags = []
    for name, pat in {
        "web": r"\b(web|browser|wasm|webassembly|pwa)\b",
        "cloud": r"\b(cloud|saas|server|backend|hosted|collab|drive)\b",
        "ai": r"\b(ai|llm|agent|whisper|transcri|mcp)\b",
        "mobile": r"\b(ipad|ios|android|tablet|mobile)\b",
        "hosting": r"\b(docker|self-?host|container|nginx|launcher|mirror)\b",
    }.items():
        if re.search(pat, hay):
            tags.append(name)
    return tags


def scan(pages_recent=10, pages_stars=5):
    seen = {}
    for page in range(1, pages_stars + 1):
        d = api("/search/repositories", {"q": "filmcraft fork:true", "per_page": 100,
                                          "page": page, "sort": "stars", "order": "desc"})
        for r in d.get("items", []):
            seen[r["full_name"]] = r
        if len(d.get("items", [])) < 100:
            break
    for page in range(1, pages_recent + 1):
        d = api("/search/repositories", {"q": "filmcraft fork:true pushed:>2026-12-01",
                                         "per_page": 100, "page": page, "sort": "updated"})
        for r in d.get("items", []):
            seen.setdefault(r["full_name"], r)
        if len(d.get("items", [])) < 100:
            break
    return seen


def divergence(full_name, default_branch="main"):
    owner, repo = full_name.split("/")
    c = api(f"/repos/storytold/filmcraft/compare/main...{owner}:{default_branch}")
    if not isinstance(c, dict) or "ahead_by" not in c:
        return None
    return {
        "ahead": c.get("ahead_by"), "behind": c.get("behind_by"),
        "files": [f["filename"] for f in c.get("files", [])[:12]],
    }


if __name__ == "__main__":
    want_div = "--divergence" in sys.argv
    seen = scan()
    rows = []
    for name, r in seen.items():
        row = {
            "name": name, "stars": r["stargazers_count"], "pushed": r["pushed_at"][:10],
            "desc": (r.get("description") or "")[:140], "tags": classify(r),
            "branch": r.get("default_branch", "main"),
        }
        if want_div and (row["tags"] or row["stars"] >= 5):
            row["divergence"] = divergence(name, row["branch"])
        rows.append(row)
    rows.sort(key=lambda x: (-(x.get("divergence") or {}).get("ahead") or 0, -x["stars"]))
    json.dump(rows, open(f"{OUT}/scan.json", "w"), indent=1)
    for row in rows[:60]:
        d = row.get("divergence")
        print(f"{row['stars']:5d} {row['pushed']} {row['name'][:44]:44s} "
              f"{','.join(row['tags']) or '-':18s} "
              f"{('ahead ' + str(d['ahead'])) if d else ''}")
    print(f"\n{len(rows)} forks enumerated; full table in {OUT}/scan.json")
