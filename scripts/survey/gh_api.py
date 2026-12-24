#!/usr/bin/env python3
"""Minimal GitHub API helper for the filmcraft surveys.

Reads the token from the local git remote URL (never prints it) and caches JSON
responses under /tmp/gh-cache so repeated calls are cheap. Used by fork_scan.py;
documented in .agents/kb-upstream-fork-survey.md.
"""
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

CACHE = "/tmp/gh-cache"
os.makedirs(CACHE, exist_ok=True)


def token():
    url = subprocess.check_output(
        ["git", "-C", os.path.dirname(__file__) + "/../..", "remote", "get-url", "origin"],
        text=True,
    ).strip()
    m = re.match(r"https://([^@]+)@", url)
    if not m:
        raise SystemExit("no token in origin remote")
    return m.group(1)


def api(path, params=None, tries=4):
    qs = ""
    if params:
        qs = "?" + "&".join(f"{k}={urllib.parse.quote(str(v), safe='')}" for k, v in params.items())
    key = re.sub(r"[^A-Za-z0-9._-]", "_", path + qs)[:180]
    cache_file = os.path.join(CACHE, key + ".json")
    if os.path.exists(cache_file):
        try:
            return json.load(open(cache_file))
        except Exception:
            pass
    req = urllib.request.Request(
        "https://api.github.com" + path + qs,
        headers={
            "Authorization": f"Bearer {token()}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "filmcraft-survey",
        },
    )
    for attempt in range(tries):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                data = json.load(r)
            with open(cache_file, "w") as f:
                json.dump(data, f)
            return data
        except urllib.error.HTTPError as e:
            if e.code in (403, 429) and attempt < tries - 1:
                time.sleep(5 * (attempt + 1))
                continue
            return {"error": e.code}
        except Exception as e:
            if attempt < tries - 1:
                time.sleep(2)
                continue
            return {"error": str(e)}
    return {}


if __name__ == "__main__":
    print(json.dumps(api(sys.argv[1] if len(sys.argv) > 1 else "/repos/storytold/filmcraft"))[:400])
