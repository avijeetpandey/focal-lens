#!/usr/bin/env python3
"""
Seed script for focal-proxy.
Writes JSON sidecar files directly into the storage directory so the dashboard
has realistic data without needing to construct binary proto payloads.
"""
import json
import os
import random
import string
import sys
from datetime import datetime, timezone, timedelta

STORAGE_DIR = os.environ.get("FOCAL_STORAGE_DIR", "/tmp/focal-proxy-data")
BATCHES_DIR = os.path.join(STORAGE_DIR, "batches")

DEVICES = [
    ("dev-a1b2c3d4", "iPhone 15 Pro", "iOS 17.4", "2.1.0"),
    ("dev-e5f6a7b8", "Pixel 8 Pro", "Android 14", "2.0.5"),
    ("dev-c9d0e1f2", "Samsung Galaxy S24", "Android 14", "2.1.0"),
    ("dev-g3h4i5j6", "iPhone 14", "iOS 17.2", "1.9.8"),
    ("dev-k7l8m9n0", "OnePlus 12", "Android 14", "2.1.0"),
]

FLUSH_REASONS = [
    ("manual",    0.30),
    ("threshold", 0.35),
    ("periodic",  0.20),
    ("crash",     0.08),
    ("sdk_stop",  0.07),
]

def random_id(n=32):
    return "".join(random.choices(string.hexdigits[:16], k=n))

def weighted_choice(choices):
    r = random.random()
    cum = 0.0
    for val, w in choices:
        cum += w
        if r < cum:
            return val
    return choices[-1][0]

def make_batch(offset_minutes: int) -> dict:
    device_id, _, os_name, app_version = random.choice(DEVICES)
    reason = weighted_choice(FLUSH_REASONS)
    received_at = (
        datetime.now(timezone.utc) - timedelta(minutes=offset_minutes)
    ).isoformat()
    event_count = random.randint(8, 240)
    compressed_bytes = event_count * random.randint(80, 320)
    return {
        "batch_id": random_id(32),
        "received_at": received_at,
        "device_id": device_id,
        "app_version": app_version,
        "os_name": os_name,
        "event_count": event_count,
        "flush_reason": reason,
        "flush_trigger_workflow_id": (
            "wf-" + random_id(8) if reason == "threshold" else ""
        ),
        "sdk_version": "0.3.1",
        "compressed_bytes": compressed_bytes,
    }

def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 40
    print(f"Seeding {n} batches into {BATCHES_DIR} …")

    # Spread batches over the last 48 hours.
    max_age_minutes = 48 * 60
    batches = []
    for i in range(n):
        offset = random.randint(0, max_age_minutes)
        b = make_batch(offset)
        batches.append(b)

    # Group by date for directory layout.
    by_date: dict[str, list] = {}
    for b in batches:
        date = b["received_at"][:10]  # YYYY-MM-DD
        by_date.setdefault(date, []).append(b)

    written = 0
    for date, day_batches in by_date.items():
        day_dir = os.path.join(BATCHES_DIR, date)
        os.makedirs(day_dir, exist_ok=True)
        for b in day_batches:
            # JSON sidecar (read by list_batches)
            json_path = os.path.join(day_dir, f"{b['batch_id']}.json")
            with open(json_path, "w") as f:
                json.dump(b, f)
            # Empty stub so get_batch_events returns a file-not-found error
            # rather than a missing-directory error.
            gz_path = os.path.join(day_dir, f"{b['batch_id']}.pb.gz")
            if not os.path.exists(gz_path):
                open(gz_path, "wb").close()
            written += 1

    print(f"Done — {written} batches written across {len(by_date)} date partition(s).")
    print(f"Storage root: {STORAGE_DIR}")

if __name__ == "__main__":
    main()
