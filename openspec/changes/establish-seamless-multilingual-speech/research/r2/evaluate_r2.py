#!/usr/bin/env python3
"""Frozen evaluator and independently specified policy controls.
Run once after finalizing planner, then rerun for reproducibility.
"""
import json, time, pathlib, statistics, resource, unicodedata as u
from collections import Counter,defaultdict
from dataclasses import replace
from planner import *
D=pathlib.Path(__file__).resolve().parent
CASES=[json.loads(x) for x in (D/"holdout.jsonl").read_text().splitlines()]
def pct(xs,p):return sorted(xs)[max(0,(len(xs)*p+99)//100-1)]
def timing(xs):return {"n":len(xs),"p50_us":pct(xs,50)/1000,"p95_us":pct(xs,95)/1000,"p99_us":pct(xs,99)/1000}
def at(s,p):
    return next(x for x in s if x["start"][0]<=p<x["end"][0])
def partition(text,p):
    off=offsets(text)
    bd=set(boundaries(text,off))
    for key in ("spans","native_runs"):
        ss=p[key]
        assert ss[0]["start"]==[0,0,0] and ss[-1]["end"]==list(off[-1]),(key,text)
        prior=0;pieces=[]
        for s in ss:
            a,b=s["start"][0],s["end"][0]
            assert a==prior and a<b and a in bd and b in bd
            assert s["start"]==list(off[a]) and s["end"]==list(off[b])
            pieces.append(text[a:b]);prior=b
        assert "".join(pieces)==text
def target_range(c):
    t=c["target_part"]; a=sum(len(s) for _,s in c["parts"][:t])
    return a,a+len(c["parts"][t][1])
def hypothesis(p,text,a,b):
    positions=[i for i in range(a,b) if 1<=props(ord(text[i]))[2]<=8]
    return {at(p["spans"],i)["hypothesis"] for i in positions}
def input_text(c):return "".join(s for _,s in c["parts"])
def r1_metrics():
    gold=[json.loads(x) for x in (D.parent/"goldens.jsonl").read_text().splitlines()]
    internal=Counter();iso=Counter();direction=Counter()
    for c in gold:
        if c["kind"]!="plain":continue
        ss=c["spans"]
        for i,sp in enumerate(ss):
            if not (0<i<len(ss)-1 and len(sp["accepted"])==1 and sp["accepted"][0] in LANG and len(sp["text"].strip().split())==1):continue
            internal["total"]+=1
            prev,nxt=ss[i-1]["accepted"],ss[i+1]["accepted"]
            l=sp["accepted"][0]
            if prev==nxt and len(prev)==1 and prev[0] in LANG and prev[0]!=l:
                iso["total"]+=1;direction[prev[0]+"->"+l]+=1
    return {"internal_single_word":internal["total"],"isolated_same_host":iso["total"],"isolated_per_direction":dict(direction)}
def policy_case(c):
    text=input_text(c);a,b=target_range(c);l=c["foreign"];h=c["host"];k=c["metadata_case"]
    oo=offsets(text)
    def hint(x,y,lang,prov="exact",revision=1,unit="utf16"):
        idx={"scalar":0,"utf8":1,"utf16":2}[unit]
        return Hint(oo[x][idx],oo[y][idx],unit,lang,revision,prov)
    hs=();manual=None
    if k=="exact":hs=(hint(a,b,l),)
    elif k=="inherited":hs=(hint(0,len(text),h,"inherited"),)
    elif k=="conflict":hs=(hint(a,b,h),)
    elif k=="manual":manual=h
    elif k=="stale":hs=(hint(a,b,h,revision=0),)
    elif k=="bad-boundary":
        # Every foreign target begins inside a nonempty source. Use a
        # negative coordinate rather than pretend all contain surrogates.
        hs=(Hint(-1,oo[b][2],"utf16",h,1),)
    elif k=="unsupported-tag":hs=(hint(a,b,"fr"),)
    for mode in ("auto","metadata","off"):
        p=plan(text,replace(Profile(),mode=mode,default=h),hs,manual=manual)
        if mode!="off":partition(text,p)
        actual=hypothesis(p,text,a,b)
        if mode=="off":expected={"und"}
        elif k=="manual":expected={h}
        elif k=="unsupported-tag":expected={"fr"}
        elif mode=="auto":expected={l}
        elif k=="exact":expected={l}
        elif k in ("inherited","conflict"):expected={h}
        else:expected={"und"}
        assert actual==expected,(c["id"],mode,actual,expected)
        if mode!="off" and k in ("stale","bad-boundary"):assert "invalid-hint" in p["diagnostics"]
    return 3
def controls():
    # Independently specified exact EGC oracles; not derived from ICU.
    checks=[
      ("A😀é אב",[0,1,2,4,5,6,7],(7,13,8)),
      ("שָׁלוֹם",[0,3,4,6,7],(7,14,7)),
      ("👩🏽‍💻",[0,4],(4,15,7)),
      ("🇮🇱",[0,2],(2,8,4)),
      ("\r\n",[0,2],(2,2,2)),
      ("й",[0,2],(2,4,2)),
      ("✈️",[0,2],(2,6,2)),
      ("👨‍👩‍👧‍👦",[0,7],(7,25,11)),
    ]
    for s,b,end in checks:
        oo,bd,_=classify(s)
        assert bd==b and oo[-1]==end,(s,bd,oo[-1])
        partition(s,plan(s))
    # Script_Extensions for shared Japanese prolonged sound mark and
    # inherited Latin accent; actual API values not guessed by names.
    assert props(ord("ー"))[0]==0 and len(props(ord("ー"))[1])>=2
    assert props(ord("\u0301"))[0]==1
    text="A😀é אב"
    invalid=[Hint(2,3,"utf16","he",1),Hint(2,4,"utf8","he",1),Hint(3,4,"scalar","ru",1)]
    assert "invalid-hint" in plan(text,hints=tuple(invalid))["diagnostics"]
    overlap=(Hint(0,1,"scalar","en",1),Hint(0,1,"scalar","ru",1))
    assert "overlapping-hints" in plan(text,hints=overlap)["diagnostics"]
    assert plan("שלום",hints=(Hint(0,4,"scalar","iw-IL",1),))["spans"][0]["hypothesis"]=="he"
    assert plan("שלום",hints=(Hint(0,8,"utf8","he",1),))["spans"][0]["evidence"]=="exact"
    assert plan("שלום",hints=(Hint(0,4,"utf16","he",1),))["spans"][0]["evidence"]=="exact"
    # No detector called for Off/metadata-only/protected; prove via mock.
    import planner
    original=planner.classify
    def refuse(*a,**kw):raise AssertionError("classification invoked")
    planner.classify=refuse
    try:
        for mode in ("metadata","off"):assert plan("שלום",replace(Profile(),mode=mode))["status"]=="planned"
        for sensitivity in ("protected","unknown"):assert plan(None,sensitivity=sensitivity)=={"status":"redacted","spans":[]}
    finally:planner.classify=original
    p=plan("שלום",replace(Profile(),voices=(Voice("en","synthetic","EN-ID",0),)))
    assert p["spans"][0]["hypothesis"]=="he" and p["spans"][0]["resolution"]=="fallback" and p["spans"][0]["effective_lang"]=="en"
    p=plan("שלום",replace(Profile(),voices=(Voice("he","synthetic","REMOTE",0,offline=False),),fallback=None))
    assert p["spans"][0]["resolution"]=="unavailable" and p["spans"][0]["effective_voice"] is None
    p=plan("שלום world мир")
    assert [n["effective_voice"] for n in p["native_runs"]]==["HE-ID","EN-ID","RU-ID"]
    assert [n["rate"] for n in p["native_runs"]]==[2,0,-2]
    assert len(plan("hello, world 123!")["native_runs"])==1
    assert len(plan("שלום world",hints=(Hint(0,10,"scalar","en",1,"inherited"),))["native_runs"])==2
    assert len(plan("שלום git status --short עכשיו",literals=((5,23),))["native_runs"])==1
    assert plan("مرحبا")["spans"][0]["hypothesis"]=="und"
    assert plan("שלום",manual="ru")["spans"][0]["hypothesis"]=="ru"
    assert plan("שלום",replace(Profile(),mode="off"),manual="ru")["spans"][0]["effective_lang"]=="en"
    for bad in ("a"*16385,"אa"*65):
        try:plan(bad)
        except ValueError:pass
        else:raise AssertionError("budget not enforced")
    try:plan("hello",hints=(Hint(0,1,"scalar","en",1),)*65)
    except ValueError:pass
    else:raise AssertionError("hint budget")
    return {"explicit_grapheme_oracles":len(checks),"metadata_offsets_and_negatives":"PASS","redaction_before_classifier":"PASS","modes_and_voices":"PASS","budget_refusals":"PASS"}
def evaluate():
    out={};raw=[]
    for orth in (False,True):
        name="script+orthography" if orth else "script"
        iso=defaultdict(Counter);distr=defaultdict(Counter);edge=Counter();lengths=defaultdict(Counter)
        class_times=[];prep_times=[];policy_n=0
        for c in CASES:
            text=input_text(c)
            if c["kind"]=="protected":
                p=plan(None,sensitivity=c["sensitivity"])
                assert p["status"]=="redacted";continue
            if c["kind"]=="policy":
                if not orth:policy_n+=policy_case(c)
                continue
            p=plan(text,orthography=orth)
            partition(text,p)
            for _ in range(10):
                t=time.perf_counter_ns();classify(text,orth);class_times.append(time.perf_counter_ns()-t)
                t=time.perf_counter_ns();plan(text,orthography=orth);prep_times.append(time.perf_counter_ns()-t)
            if c["kind"] in ("isolated","distractor"):
                a,b=target_range(c);observed=hypothesis(p,text,a,b)
                key=c["host"]+"->"+c["foreign"]
                ctr=iso[key] if c["kind"]=="isolated" else distr[c["foreign"]]
                ctr["total"]+=1
                if observed=={c["foreign"]}:kind="correct"
                elif observed=={"und"}:kind="abstained"
                else:kind="wrong"
                ctr[kind]+=1
                if c["kind"]=="isolated":
                    n=sum(1 for ch in text[a:b] if 1<=props(ord(ch))[2]<=5)
                    z=lengths["1-2" if n<=2 else "3-5" if n<=5 else "6+"]
                    z["total"]+=1;z[kind]+=1
                    if len(p["native_runs"])!=3:ctr["unexpected_native_run_count"]+=1
                eff={at(p["spans"],i)["effective_lang"] for i in range(a,b) if 1<=props(ord(text[i]))[2]<=8}
                request={at(p["spans"],i)["requested_route"] for i in range(a,b) if 1<=props(ord(text[i]))[2]<=8}
                raw.append({"candidate":name,"id":c["id"],"target":c["foreign"],"observed":sorted(observed),"result":kind,"requested_routes":sorted(request),"effective_languages":sorted(eff),"native_runs":len(p["native_runs"])})
            else:
                edge["partition_pass"]+=1
                n=0
                for l,s in c["parts"]:
                    a=n;b=n+len(s);n=b
                    if l=="und":continue
                    observed=hypothesis(p,text,a,b)
                    if not observed:
                        edge["nonlexical_labeled_parts_excluded"]+=1;continue
                    edge["lexical_parts"]+=1
                    if observed<=set(l.split("/")):edge["lexical_parts_correct"]+=1
                    else:raw.append({"candidate":name,"id":c["id"],"edge_part":s,"target":l,"observed":sorted(observed)})
        out[name]={"isolated":iso,"distractors":distr,"lengths":lengths,"edge":edge,"metadata_mode_cases":policy_n,
                  "classification":timing(class_times),"full_plan":timing(prep_times)}
    return out,raw
def main():
    import argparse
    ap=argparse.ArgumentParser();ap.add_argument("--record",action="store_true");a=ap.parse_args()
    r1=r1_metrics();ct=controls()
    frozen_gold=[json.loads(x) for x in (D/"goldens.jsonl").read_text().splitlines()]
    assert len(frozen_gold)==len(CASES)
    for c,g in zip(CASES,frozen_gold):
        text=input_text(c); oo=offsets(text); n=0
        assert c["id"]==g["id"] and text==g["text"] and len(c["parts"])==len(g["spans"])
        for (label,value),sp in zip(c["parts"],g["spans"]):
            end=n+len(value)
            assert sp["start"]==list(oo[n]) and sp["end"]==list(oo[end]) and sp["accepted"]==label.split("/") and sp["text"]==value
            n=end
        assert n==len(text)
    # Separate stress from held-out accuracy; long monolingual and highly
    # alternating workloads report typed refusal rather than truncate.
    stress=[]
    for text in ("a"*16384,"word "*1000,"אa"*65):
        for f in (classify,plan):
            start=time.perf_counter_ns()
            try:f(text);status="ok"
            except ValueError as e:status=str(e)
            stress.append({"bytes":len(text.encode()),"stage":f.__name__,"status":status,"elapsed_us":(time.perf_counter_ns()-start)/1000})
    metrics,raw=evaluate()
    result={"icu_unicode":unicode_version(),"corpus_cases":len(CASES),"r1_corrected":r1,"controls":ct,
            "metrics":metrics,"stress":stress,"peak_rss_kib_process":resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
            "limitations":"Research Python/ICU process only; warm calls include EGC/offsets; no native synthesis, audio, source-to-formatted-text mapping, or production ledger. RSS is process peak, not increment. No independent human review."}
    print(json.dumps(result,ensure_ascii=False,indent=2))
    if a.record:
        (D/"results.json").write_text(json.dumps(result,ensure_ascii=False,indent=2)+"\n")
        (D/"predictions.jsonl").write_text("".join(json.dumps(r,ensure_ascii=False)+"\n" for r in raw))
    elif (D/"predictions.jsonl").exists():
        assert [json.loads(x) for x in (D/"predictions.jsonl").read_text().splitlines()]==raw
if __name__=="__main__":main()
