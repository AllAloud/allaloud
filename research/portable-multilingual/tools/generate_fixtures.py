#!/usr/bin/env python3
"""Derive portable test TSV from the exact frozen project R2 and independent synthetic phrases."""
import json
import unicodedata
from pathlib import Path
testdir=Path(__file__).resolve().parent.parent/'tests'
rows=[];distr=[];edges=[]
def row(id,lang,prefix,target,suffix):
    text=prefix+target+suffix
    positions=[len((prefix+target[:i]).encode()) for i,ch in enumerate(target) if unicodedata.category(ch)[0] in ('L','M')]
    return '\t'.join((id,lang,text.encode().hex(),','.join(map(str,positions))))
for c in map(json.loads,(testdir/'frozen-r2.jsonl').read_text().splitlines()):
    p=[x[1] for x in c['parts']]
    if c['kind'] in ('isolated','distractor'):
        i=c['target_part']
        entry=row(c['id'],c['foreign'],''.join(p[:i]),p[i],''.join(p[i+1:]))
        (rows if c['kind']=='isolated' else distr).append(entry)
    elif c['kind']=='edge':
        edges.append('\t'.join([c['id'],''.join(p).encode().hex()]))
for i,(_,lang,a,b,c) in enumerate(json.loads((testdir/'independent-phrases.json').read_text())):
    rows.append(row('independent-'+str(i),lang,a,b,c))
for name,lines in [('holdout',rows),('distractors',distr),('edges',edges)]:
    (testdir/(name+'.tsv')).write_text('\n'.join(lines)+'\n')
print(len(rows),len(distr),len(edges))
