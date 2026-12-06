"""Emit fixed synthetic terminal data and an independent journal."""
import argparse
import json
import time
from pathlib import Path


def output_plan(mode):
    if mode == "review":
        return [("line", "Review start"),
                ("line", "Wrapped logical line: " + "pear " * 35 + "end of logical line"),
                ("line", "Review middle"), ("line", "Review final")]
    if mode == "redraw":
        return [("overwrite", "Progress 10%"), ("overwrite", "Progress 50%"),
                ("line", "Progress 100%"), ("alternate-enter", ""),
                ("line", "Synthetic alternate screen"), ("alternate-exit", ""),
                ("line", "Synthetic final")]
    return [("line", line) for line in
            ["Synthetic repeat", "Synthetic repeat",
             *[f"Synthetic burst {n:02}" for n in range(32)], "Synthetic final"]]


def run(journal, delay, mode="burst"):
    with Path(journal).open("x", encoding="utf-8") as log:
        alternate = False
        try:
            for seq, (kind, line) in enumerate(output_plan(mode), 1):
                if kind == "overwrite":
                    print(line, end=chr(13), flush=True)
                elif kind == "alternate-enter":
                    print(chr(27) + "[?1049h", end="", flush=True)
                    alternate = True
                elif kind == "alternate-exit":
                    print(chr(27) + "[?1049l", end="", flush=True)
                    alternate = False
                else:
                    print(line, flush=True)
                log.write(json.dumps({"emission": seq, "kind": kind, "text": line}) + "\n")
                log.flush()
                if mode != "burst" or seq <= 2:
                    time.sleep(delay)
        finally:
            if alternate:
                print(chr(27) + "[?1049l", end="", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("journal", help="new path inside a disposable fixture directory")
    parser.add_argument("--delay", type=float, default=0.25)
    parser.add_argument("--mode", choices=("burst", "review", "redraw"), default="burst")
    args = parser.parse_args()
    if not 0 <= args.delay <= 2:
        parser.error("delay must be between zero and two seconds")
    run(args.journal, args.delay, args.mode)
