#!/usr/bin/env python3
"""Generate one frozen synthetic fixture; stdout only, no protected content."""
import argparse,html,json,pathlib
D=pathlib.Path(__file__).resolve().parent
p=argparse.ArgumentParser()
p.add_argument("case")
p.add_argument("--mode",choices=["text","plain","exact","inherited","conflict"],default="plain")
a=p.parse_args()
c=next((json.loads(l) for l in (D/"holdout.jsonl").read_text().splitlines() if json.loads(l)["id"]==a.case),None)
if c is None or c["kind"]=="protected":p.error("unknown or protected case")
parts=c["parts"]
text="".join(t for _,t in parts)
if a.mode=="text":print(text,end="")
else:
    host=c.get("host") or next((l.split("/")[0] for l,t in parts if l.split("/")[0] in ("en","he","ru")),"en")
    wrong=next(l for l in ("en","he","ru") if l!=host)
    root=f' lang="{wrong}"' if a.mode=="inherited" else ""
    out=[]
    for l,t in parts:
        v=html.escape(t)
        if a.mode in ("exact","conflict") and l!="und" and "/" not in l:
            tag=l if a.mode=="exact" else next(x for x in ("en","he","ru") if x!=l)
            v=f'<span lang="{tag}">{v}</span>'
        out.append(v)
    print('<!doctype html><html'+root+'><head><meta charset="utf-8"><title>Synthetic multilingual fixture</title></head><body><p dir="auto" style="white-space:pre-wrap">'+''.join(out)+'</p></body></html>')
