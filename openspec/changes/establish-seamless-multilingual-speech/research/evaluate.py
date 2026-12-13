#!/usr/bin/env python3
"""Research-only baseline, no third-party dependencies or production integration.
Names/categories approximate Script, NOT UAX 24/29. No claim about native speech.
Source labels were authored before predictions. Run on synthetic data only.
"""
import json, pathlib, unicodedata as u, time, statistics, sys
from collections import Counter, defaultdict
D=pathlib.Path(__file__).resolve().parent
CASES=json.loads((D/"cases.json").read_text())
def coords(s):
    return [len(s),len(s.encode("utf-8")),len(s.encode("utf-16-le"))//2]
def golden(c):
    text="".join(t for _,t in c["parts"])
    n=0; spans=[]
    for tag,t in c["parts"]:
        assert t and tag
        end=n+len(t)
        spans.append(dict(text=t, accepted=tag.split("/"), start=coords(text[:n]), end=coords(text[:end])))
        n=end
    assert n==len(text)
    return dict(id=c["id"],kind=c["kind"],text=text,spans=spans,
                expected_policy=("no_processing" if c["kind"]=="protected" else
                "manual_en" if c["kind"]=="manual-en" else "see-policy.md"))
def classify(text):
    out=[]; prior="und"
    for ch in text:
        cat=u.category(ch)
        if cat.startswith("M"):
            lang=prior
        elif cat.startswith("L"):
            name=u.name(ch,"")
            lang=next((l for s,l in (("HEBREW","he"),("LATIN","en"),("CYRILLIC","ru")) if s in name),"und")
            prior=lang
        else:
            lang="und"; prior="und"
        out.append(lang)
    return out
def runs(text,labels):
    if not text:return []
    result=[]; start=0
    for end in range(1,len(text)+1):
        if end==len(text) or labels[end]!=labels[start]:
            result.append(dict(label=labels[start],start=coords(text[:start]),end=coords(text[:end])))
            start=end
    return result
def pct(values,p):
    return sorted(values)[max(0,(len(values)*p+99)//100-1)]
def main():
    gold=[golden(c) for c in CASES]
    assert len({g["id"] for g in gold})==len(gold)
    results=[]; totals=defaultdict(Counter); times=[]; single=Counter()
    for g in gold:
        text=g["text"]
        # Never pass protected text to the baseline; the fixture is synthetic.
        if g["kind"]=="protected":
            results.append(dict(id=g["id"],status="NOT PROCESSED (harness exclusion, not product proof)"));continue
        labels=classify(text)
        for _ in range(100):
            t=time.perf_counter_ns(); classify(text); times.append(time.perf_counter_ns()-t)
        errors=[]
        for sp in g["spans"]:
            a,b=sp["start"][0],sp["end"][0]
            actual=labels[a:b]
            accepted=sp["accepted"]
            # Score letters/marks only, not punctuation. All P1 ambiguity and
            # unsupported languages are separate; no forced three-language score.
            positions=[i for i in range(b-a) if u.category(text[a+i])[0] in "LM"]
            if not positions or accepted==["und"]:continue
            kind="supported" if len(accepted)==1 and accepted[0] in ("en","he","ru") else ("ambiguous" if len(accepted)>1 else "unsupported")
            counter=totals[kind+"/"+accepted[0]]
            counter["letters"]+=len(positions)
            wrong=[i for i in positions if actual[i] not in accepted]
            counter["correct"]+=len(positions)-len(wrong)
            counter["spans"]+=1;counter["exact"]+=not wrong
            if wrong:errors.append(dict(text=sp["text"],accepted=accepted,predicted=sorted(set(actual[i] for i in positions))))
            if kind=="supported" and g["kind"]=="plain" and len(g["spans"])>=3 and a>0 and b<len(text) and len(sp["text"].strip().split())==1:
                single["total"]+=1;single["exact"]+=not wrong
        results.append(dict(id=g["id"],kind=g["kind"],runs=runs(text,labels),errors=errors))
    print(json.dumps(dict(python=sys.version.split()[0],unicode=u.unidata_version,cases=len(gold),processed=len(gold)-1,
        totals=totals,single_foreign_internal_span=single, timing_ns=dict(samples=len(times),p50=pct(times,50),p95=pct(times,95),p99=pct(times,99)),
        limitations="warm Python classification only; includes interpreter; excludes mapping, policy, formatting, I/O, synthesis; not a release benchmark"),ensure_ascii=False,indent=2))
    if "--write" in sys.argv:
        (D/"goldens.jsonl").write_text("".join(json.dumps(g,ensure_ascii=False)+"\n" for g in gold))
        (D/"baseline-cases.jsonl").write_text("".join(json.dumps(g,ensure_ascii=False)+"\n" for g in results))
    else:
        assert [json.loads(x) for x in (D/"goldens.jsonl").read_text().splitlines()]==gold
        assert [json.loads(x) for x in (D/"baseline-cases.jsonl").read_text().splitlines()]==results
if __name__=="__main__":main()
