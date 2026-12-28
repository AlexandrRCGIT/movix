"""Read-only, credential-free catalog completeness report. Run on a local SQLite backup."""
import collections
import json
import pathlib
import sqlite3
import sys


def report(path):
    db = sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)
    db.execute("BEGIN")
    totals = collections.defaultdict(collections.Counter)
    seen = set()
    titles = 0
    for (body,) in db.execute("SELECT body FROM collector_object WHERE until IS NULL"):
        title = json.loads(body)
        titles += 1
        for source in title["sources"]:
            provider = source["provider"]
            key = provider, source["material_id"]
            row = totals[provider]
            row["materials"] += 1
            row["duplicate_material_ids"] += int(key in seen)
            seen.add(key)
            row["translations"] += int(bool(source.get("translation")))
            row["missing_poster"] += int(not source.get("poster"))
            row["missing_description"] += int(not source.get("synopsis"))
            episodes = [e for s in source.get("seasons", []) for e in s.get("episodes", [])]
            row["episodes"] += len(episodes)
            row["available_episodes"] += sum(bool(e.get("available")) for e in episodes)
            row["missing_episode_data"] += int(not episodes and not source.get("player"))
    for name, checked, changed, staged in db.execute("""
        SELECT s.source,s.checked,s.changed,
        (SELECT count(*) FROM collector_stage t WHERE t.source=s.source)
        FROM collector_state s
    """):
        totals[name].update(checked_at=checked or 0, changed_at=changed or 0, staged=staged)
    db.close()
    return {"titles": titles, "providers": totals}


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python3 tools/catalog-report.py PATH_TO_CATALOG_SQLITE")
    print(json.dumps(report(pathlib.Path(sys.argv[1])), indent=2))
