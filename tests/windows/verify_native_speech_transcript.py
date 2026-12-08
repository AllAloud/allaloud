"""Strict oracle for the explicit synthetic native-reader transcript.

The expected array must come from the independent fixture/pronunciation
oracle, never from the submitted records. This validates the exact accepted
text and native receipt order, not acoustic output or independent stop.
"""
import argparse
import json
from pathlib import Path

PREFIX = "synthetic_speech_json "
PROFILE_PREFIX = "synthetic_selected_profile_json "
MAX_LOG_BYTES = 2 * 1024 * 1024
MAX_OPERATIONS = 64
IDENTITY = ("tag", "epoch", "document_epoch", "manager_revision", "stream")
STAGES = ("submitted", "started", "ended", "drained")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(log, expected, case="completion", expected_profile=None):
    require(case in ("completion", "interruption"), "unknown test case")
    require(isinstance(expected, list) and 0 < len(expected) <= MAX_OPERATIONS
            and all(isinstance(t, str) and t and len(t.encode("utf-16-le")) <= 1024
                    for t in expected), "independent expected speech array invalid")
    require(len(log.encode("utf-8")) <= MAX_LOG_BYTES, "log exceeds bounded fixture size")
    texts = expected if case == "completion" else expected[:1]
    records = []
    profiles = []
    for line in log.split("\n"):
        if line.startswith(PREFIX):
            require(len(records) < MAX_OPERATIONS * len(STAGES), "extra speech records")
            records.append(json.loads(line[len(PREFIX):]))
        elif line.startswith(PROFILE_PREFIX):
            require(not profiles, "duplicate selected-profile receipt")
            profiles.append(json.loads(line[len(PROFILE_PREFIX):]))
    if expected_profile is not None:
        require(isinstance(expected_profile, dict)
                and set(expected_profile) == {"voice_id", "rate", "volume"}
                and isinstance(expected_profile["voice_id"], str)
                and bool(expected_profile["voice_id"])
                and type(expected_profile["rate"]) is int
                and -10 <= expected_profile["rate"] <= 10
                and type(expected_profile["volume"]) is int
                and 0 <= expected_profile["volume"] <= 100,
                "independent expected profile invalid")
        require(len(profiles) == 1 and isinstance(profiles[0], dict)
                and set(profiles[0]) == set(expected_profile)
                and type(profiles[0]["rate"]) is int
                and type(profiles[0]["volume"]) is int
                and profiles[0] == expected_profile,
                "observed selected profile mismatch or missing")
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
            "transcript": "passed",
            "selected_profile": "passed" if expected_profile is not None else "not-checked",
            "acoustic": "not-established-by-transcript"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", required=True, type=Path)
    parser.add_argument("--expected", required=True, type=Path,
                        help="independent JSON array of exact expected native input strings")
    parser.add_argument("--case", choices=("completion", "interruption"), default="completion")
    parser.add_argument("--expected-voice", help="independently selected exact installed token")
    parser.add_argument("--expected-rate", type=int, default=0)
    parser.add_argument("--expected-volume", type=int, default=100)
    args = parser.parse_args()
    try:
        require(args.log.stat().st_size <= MAX_LOG_BYTES, "log exceeds bounded fixture size")
        require(args.expected.stat().st_size <= MAX_LOG_BYTES, "expected oracle exceeds bounded size")
        profile = ({"voice_id": args.expected_voice, "rate": args.expected_rate,
                    "volume": args.expected_volume} if args.expected_voice else None)
        result = verify(args.log.read_text(encoding="utf-8-sig"),
                        json.loads(args.expected.read_text(encoding="utf-8-sig")),
                        args.case, profile)
        print(json.dumps(result, sort_keys=True))
    except (OSError, ValueError) as error:
        parser.exit(1, f"native speech transcript refused: {error}\n")


if __name__ == "__main__":
    main()
