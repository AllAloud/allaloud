"""Fixed synthetic output only; no command evaluation or input capture."""
import argparse
import json
import time
from pathlib import Path


def run(journal, delay):
    with Path(journal).open("x", encoding="utf-8") as log:
        for seq, line in enumerate(["Synthetic repeat", "Synthetic repeat", *[f"Synthetic burst {n:02}" for n in range(32)], "Synthetic final"], 1):
            print(line, flush=True)
            log.write(json.dumps({"emission": seq, "text": line}) + "\n")
            log.flush()
            if seq <= 2:
                time.sleep(delay)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("journal", help="new path inside a disposable fixture directory")
    parser.add_argument("--delay", type=float, default=0.25)
    args = parser.parse_args()
    if not 0 <= args.delay <= 2:
        parser.error("delay must be between zero and two seconds")
    run(args.journal, args.delay)
