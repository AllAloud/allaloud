#!/usr/bin/env python3
"""Supplement to immutable R2. No timing campaign, model or native speech.
Expected sequences derived from author labels, not predicted output.
"""
import json,sys,pathlib
from collections import Counter,defaultdict
from dataclasses import replace
D=pathlib.Path(__file__).resolve().parent
R=D.parent/"r2"
sys.path.insert(0,str(R))
from planner import plan,Profile,Voice,Hint
LANG={"en","he","ru"}
def read(path):
    return [json.loads(l) for l in path.read_text().splitlines()]
def coords(t,i):
    return [i,len(t[:i].encode("utf-8")),len(t[:i].encode("utf-16-le"))//2]
def partition(t,rows):
    p=0
    for s in rows:
        a,b=s["start"][0],s["end"][0]
        assert a==p and a<b and s["start"]==coords(t,a) and s["end"]==coords(t,b)
        p=b
    assert p==len(t)
def expect_control(c):
    t=c["text"]
    p=Profile(mode=c.get("mode","auto"),fallback=c.get("fallback","en"))
    if "voices" in c:p=replace(p,voices=tuple(Voice(**v) for v in c["voices"]))
    hints=tuple(Hint(**h) for h in c.get("hints",[]))
    result=plan(t,p,hints,manual=c.get("manual"),orthography=c.get("orthography",False),literals=tuple(tuple(x) for x in c.get("literals",[])))
    assert result["status"]=="planned",c["id"]
    for key in ("spans","native_runs"):partition(t,result[key])
    # Full run sequence and exact source boundaries, not just count.
    actual=[[s["start"][0],s["end"][0],s["effective_lang"],s["effective_voice"],s["rate"]] for s in result["native_runs"]]
    assert actual==c["runs"],(c["id"],actual,c["runs"])
    evidence=[]
    for a,b,h,ev,requested,eff,resolution in c["checks"]:
        s=[s for s in result["spans"] if s["start"][0]<=a and b<=s["end"][0]]
        assert len(s)==1,(c["id"],a,b,result)
        x=s[0]
        actual=[x[k] for k in ("hypothesis","evidence","requested_route","effective_lang","resolution")]
        assert actual==[h,ev,requested,eff,resolution],(c["id"],actual,[h,ev,requested,eff,resolution])
        evidence.append([a,b,*actual])
    for diagnostic in c.get("diagnostics",[]):assert diagnostic in result["diagnostics"]
    return {"id":c["id"],"runs":[[s["start"][0],s["end"][0],s["effective_lang"],s["effective_voice"],s["rate"]] for s in result["native_runs"]],"evidence":evidence,"diagnostics":result["diagnostics"]}
def main():
    cases=read(R/"holdout.jsonl")
    distractors={c["id"]:c for c in cases if c["kind"]=="distractor"}
    metrics=defaultdict(Counter)
    ids=defaultdict(set)
    for r in read(R/"predictions.jsonl"):
        if r["id"] not in distractors:continue
        assert r["id"] not in ids[r["candidate"]]
        ids[r["candidate"]].add(r["id"])
        c=metrics[r["candidate"]]
        c["total"]+=1
        c["hypothesis_"+r["result"]]+=1
        eff=r["effective_languages"]
        assert len(eff)==1 and eff[0] in LANG
        c["effective_supported_voice"]+=1
        c["effective_"+eff[0]]+=1
        if r["result"]=="abstained":
            assert r["requested_routes"]==["und"] and eff==["en"]
            c["abstained_effective_en"]+=1
    assert len(metrics)==2 and all(ids[k]==set(distractors) for k in metrics)
    assert metrics["script"]["hypothesis_wrong"]==40 and metrics["script"]["abstained_effective_en"]==10
    assert metrics["script+orthography"]["hypothesis_wrong"]==35 and metrics["script+orthography"]["abstained_effective_en"]==15
    # Independent full native-run oracle from frozen labels. Offset rule:
    # source host prefix, exact foreign word, then following neutral prefix
    # (space/punctuation) goes to previous run until first host letter.
    # No planner/ICU query used to construct expected ranges. For these
    # frozen isolated examples host suffix starts with punctuation/space
    # followed by a host-script letter (Unicode category from Python).
    import unicodedata
    sequence_counts=Counter()
    oracle=[]
    for c in cases:
        if c["kind"]!="isolated":continue
        (h,a),(f,b),(h2,z)=c["parts"]
        assert h==h2 and h!=f and h in LANG and f in LANG
        t=a+b+z
        x=len(a)
        y=x+len(b)+next(i for i,ch in enumerate(z) if unicodedata.category(ch).startswith("L"))
        expected=[(0,x,h),(x,y,f),(y,len(t),h)]
        oracle.append({"id":c["id"],"runs":[{"start":coords(t,l),"end":coords(t,r),"language":k} for l,r,k in expected]})
        for orth in (False,True):
            p=plan(t,orthography=orth)
            partition(t,p["native_runs"])
            actual=[(s["start"][0],s["end"][0],s["effective_lang"]) for s in p["native_runs"]]
            assert actual==expected,(c["id"],orth,actual,expected)
            sequence_counts["orthography" if orth else "script"]+=1
    controls=[expect_control(c) for c in read(D/"negative-controls.jsonl")]
    # Explicit unavailable is not a speakable run. Consumer MUST fail
    # closed or request approved fallback, never skip it to continue.
    result={"distractor_hypothesis_vs_effective":metrics,"full_run_sequence_and_offset_checks":sequence_counts,
      "controls":controls,"unique_voice_texts":9,"local_pcm_trials":90,
      "limits":"Stored R2 distractor evidence; single untimed pass over 300 isolated cases per candidate; synthetic controls only, no actual voice, native output, or independent human review."}
    out=json.dumps(result,ensure_ascii=False,indent=2)+"\n"
    gold="".join(json.dumps(x,ensure_ascii=False)+"\n" for x in oracle)
    if "--record" in sys.argv:
        (D/"results.json").write_text(out)
        (D/"expected-runs.jsonl").write_text(gold)
    else:
        assert (D/"results.json").read_text()==out
        assert (D/"expected-runs.jsonl").read_text()==gold
    print(out,end="")
if __name__=="__main__":main()
