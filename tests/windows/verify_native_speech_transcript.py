"""Strict oracle for the explicit synthetic native-reader transcript.

The expected array must come from the independent fixture/pronunciation
oracle, never from the submitted records. This validates the exact accepted
text and native receipt order, not acoustic output or independent stop.
"""
import argparse
import json
from pathlib import Path

PREFIX = "synthetic_speech_json "
MAX_LOG_BYTES = 2 * 1024 * 1024
MAX_OPERATIONS = 64
IDENTITY = ("tag", "epoch", "document_epoch", "manager_revision", "stream")
STAGES = ("submitted", "started", "ended", "drained")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(log, expected, case="completion"):
    require(case in ("completion", "interruption"), "unknown test case")
    require(isinstance(expected, list) and 0 < len(expected) <= MAX_OPERATIONS
            and all(isinstance(t, str) and t and len(t.encode("utf-16-le")) <= 1024
                    for t in expected), "independent expected speech array invalid")
    require(len(log.encode("utf-8")) <= MAX_LOG_BYTES, "log exceeds bounded fixture size")
    texts = expected if case == "completion" else expected[:1]
    records = []
    for line in log.split("\n"):
        if line.startswith(PREFIX):
            require(len(records) < MAX_OPERATIONS * len(STAGES), "extra speech records")
            records.append(json.loads(line[len(PREFIX):]))
    require(len(records) == len(texts) * len(STAGES), "missing or extra speech receipts")
    tags = set()
    for index, text in enumerate(texts):
        original = None
        for offset, stage in enumerate(STAGES):
            record = records[index * len(STAGES) + offset]
            required = set(IDENTITY) | {"stage"}
            if stage == "submitted":
                required.add("text")
            elif stage == "drained":
                required.add("outcome")
            require(isinstance(record, dict) and set(record) == required,
                    f"operation {index}: unexpected receipt fields")
            require(record["stage"] == stage, f"operation {index}: receipt order mismatch")
            require(all(type(record[k]) is int and record[k] >= 0 for k in IDENTITY)
                    and record["tag"] > 0 and record["stream"] > 0
                    and record["manager_revision"] > 0,
                    f"operation {index}: invalid original identity")
            identity = tuple(record[k] for k in IDENTITY)
            if stage == "submitted":
                require(record["tag"] not in tags, f"operation {index}: repeated original tag")
                tags.add(record["tag"])
                original = identity
                require(record["text"] == text, f"operation {index}: submitted text mismatch")
            else:
                require(identity == original, f"operation {index}: foreign native receipt")
            if stage == "drained":
                outcome = "completed" if case == "completion" else "cancelled"
                require(record["outcome"] == outcome,
                        f"operation {index}: native drain outcome mismatch")
    return {"case": case, "operations": len(texts), "receipts": len(records),
            "transcript": "passed", "acoustic": "not-established-by-transcript"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", required=True, type=Path)
    parser.add_argument("--expected", required=True, type=Path,
                        help="independent JSON array of exact expected native input strings")
    parser.add_argument("--case", choices=("completion", "interruption"), default="completion")
    args = parser.parse_args()
    try:
        require(args.log.stat().st_size <= MAX_LOG_BYTES, "log exceeds bounded fixture size")
        require(args.expected.stat().st_size <= MAX_LOG_BYTES, "expected oracle exceeds bounded size")
        result = verify(args.log.read_text(encoding="utf-8-sig"),
                        json.loads(args.expected.read_text(encoding="utf-8-sig")), args.case)
        print(json.dumps(result, sort_keys=True))
    except (OSError, ValueError) as error:
        parser.exit(1, f"native speech transcript refused: {error}\n")


if __name__ == "__main__":
    main()
