#!/usr/bin/env python3
"""Research size sweep; not a production latency benchmark."""
import json, time, resource, sys
from planner import classify,plan
from evaluate_r2 import timing
# Long synthetic workload includes natural repeated word boundaries
# and worst-case many distinct script transitions. No private content.
def measure(text,fn,n):
    ts=[];statuses={}
    for _ in range(n):
        t=time.perf_counter_ns()
        try:fn(text);s="ok"
        except ValueError as e:s=str(e)
        ts.append(time.perf_counter_ns()-t);statuses[s]=statuses.get(s,0)+1
    return {"timing":timing(ts),"status":statuses}
def main():
    cases=[("short", "לחץ על Settings כדי להמשיך.",100),
           ("medium",("Please review the document before closing. "*6).rstrip(),100),
           ("1k",("Please review the document before closing. "*24).rstrip(),50),
           ("5k_words","word "*1000,30),
           ("16k_no_spaces","a"*16384,30),
           ("high_switch","אa"*65,50)]
    rows=[]
    for name,text,n in cases:
        rows.append({"case":name,"bytes":len(text.encode("utf-8")),"scalars":len(text),"classification":measure(text,classify,n),
                     "full_plan":measure(text,plan,n)})
    print(json.dumps({"rows":rows,"process_peak_rss_kib":resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        "limits":"Single Python process, warm property cache, no CPU isolation, n=30/50/100 tails descriptive, no native/audio or production allocation claim"},indent=2))
if __name__=="__main__":main()
