#!/usr/bin/env python3
"""Render one original synthetic case as text or an HTML accessibility fixture.
No protected fixture is rendered. No network or third-party packages.
"""
import argparse, html, json
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("case")
p.add_argument("--mode", choices=["text","plain","exact","inherited","conflict"], default="plain")
a=p.parse_args()
cases=json.loads(Path(__file__).with_name("cases.json").read_text())
c=next((c for c in cases if c["id"]==a.case),None)
if c is None or c["kind"]=="protected":
    p.error("unknown case or protected fixture; protected control must be created separately")
text="".join(s for _,s in c["parts"])
if a.mode=="text":
    print(text,end="")
else:
    first=next((l.split("/")[0] for l,_ in c["parts"] if l.split("/")[0] in ("en","he","ru")),"en")
    wrong=next(l for l in ("en","he","ru") if l!=first)
    attr=f' lang="{wrong}"' if a.mode=="inherited" else ""
    parts=[]
    for l,s in c["parts"]:
        tag=l.split("/")[0]
        escaped=html.escape(s)
        if a.mode=="conflict" and tag in ("en","he","ru"):
            tag=next(t for t in ("en","he","ru") if t!=tag)
        if a.mode in ("exact","conflict") and tag in ("en","he","ru"):
            escaped=f'<span lang="{tag}">{escaped}</span>'
        parts.append(escaped)
    print('<!doctype html><html'+attr+'><head><meta charset="utf-8"><title>Synthetic fixture</title></head><body><p dir="auto" style="white-space: pre-wrap">'+''.join(parts)+'</p></body></html>')
