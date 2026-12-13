#!/usr/bin/env python3
"""R2 isolated research planner. Requires already-installed ICU 76 (Linux).
No production code or dependency changes. Do not use on real/private content.
"""
import ctypes as C
from dataclasses import dataclass
from functools import lru_cache
import re

I=C.c_int32
U=C.c_uint16
P=C.c_void_p
uc=C.CDLL("libicuuc.so.76")
i18=C.CDLL("libicui18n.so.76")
def bind(lib,name,ret,args):
    f=getattr(lib,name+"_76")
    f.restype=ret
    f.argtypes=args
    return f
getscript=bind(uc,"uscript_getScript",I,[I,C.POINTER(I)])
getext=bind(uc,"uscript_getScriptExtensions",I,[I,C.POINTER(I),I,C.POINTER(I)])
category=bind(uc,"u_charType",C.c_int8,[I])
version=bind(uc,"u_getUnicodeVersion",None,[C.POINTER(C.c_uint8)])
bopen=bind(i18,"ubrk_open",P,[I,C.c_char_p,C.POINTER(U),I,C.POINTER(I)])
bfirst=bind(i18,"ubrk_first",I,[P])
bnext=bind(i18,"ubrk_next",I,[P])
bclose=bind(i18,"ubrk_close",None,[P])
SCRIPT={8:"ru",19:"he",25:"en"}
LANG=set(SCRIPT.values())
NEUTRAL={0,1}
MAX_BYTES=16384
MAX_SPANS=64
MAX_EVIDENCE=256
MAX_HINTS=64
# Documented linguistic cues, not fitted to frozen fixtures. Abstain only.
CYR_DISTINCT=set("іїєґўІЇЄҐЎ")
YID_DISTINCT=set("װױײ")
LITERAL=re.compile(r"https?://[^\s<>]+|\b[\w]+_[\w]+\([^\n()]{0,128}\)")
def check(err):
    if err.value>0: raise ValueError("ICU error "+str(err.value))
def unicode_version():
    v=(C.c_uint8*4)()
    version(v)
    return ".".join(map(str,v))
def offsets(text):
    # [scalar, UTF8 byte, UTF16 code unit] at every scalar boundary.
    out=[(0,0,0)]
    b=u=0
    for i,ch in enumerate(text,1):
        b+=len(ch.encode("utf-8"))
        u+=1+(ord(ch)>0xffff)
        out.append((i,b,u))
    return out
@lru_cache(maxsize=4096)
def props(cp):
    err=I(0)
    sc=getscript(cp,C.byref(err));check(err)
    arr=(I*64)()
    err=I(0)
    n=getext(cp,arr,64,C.byref(err));check(err)
    if not 1<=n<=64: raise ValueError("script extension bounds")
    return sc,frozenset(arr[:n]),category(cp)
def bounded(text):
    # Limit scalar count before encoding. Reject, don't truncate.
    if len(text)>MAX_BYTES or len(text.encode("utf-8"))>MAX_BYTES:
        raise ValueError("source budget")
def boundaries(text,off):
    data=text.encode("utf-16-le")
    if not data:return [0]
    buf=(U*(len(data)//2)).from_buffer_copy(data)
    idx={x[2]:x[0] for x in off}
    err=I(0)
    h=bopen(0,b"root",buf,len(buf),C.byref(err))
    if not h:check(err);raise ValueError("no break iterator")
    try:
        check(err)
        x=bfirst(h)
        out=[]
        while x!=-1:
            if x not in idx: raise ValueError("non-scalar ICU boundary")
            out.append(idx[x]);x=bnext(h)
        if out[0]!=0 or out[-1]!=len(text) or any(a>=b for a,b in zip(out,out[1:])):
            raise ValueError("invalid grapheme partition")
        return out
    finally:bclose(h)
@dataclass(frozen=True)
class Cluster:
    a:int
    b:int
    language:str
    evidence:str
def cluster_class(text,a,b):
    # Base letters determine strong script; marks may restrict but not
    # split the grapheme. Script_Extensions handles shared-script letters.
    base=[]; marks=[]
    for ch in text[a:b]:
        sc,ext,cat=props(ord(ch))
        if 1<=cat<=5:
            possible=(ext-NEUTRAL)
            if sc not in NEUTRAL: possible=frozenset({sc})
            base.append(possible)
        elif 6<=cat<=8:
            marks.append((sc,ext))
    if not base:
        return Cluster(a,b,"und","neutral")
    possible=set(base[0])
    for x in base[1:]:possible.intersection_update(x)
    if len(possible)!=1:return Cluster(a,b,"und","unknown-script")
    sc=next(iter(possible))
    for m,ext in marks:
        if m not in NEUTRAL and sc not in ext:
            return Cluster(a,b,"und","mixed-grapheme")
    return Cluster(a,b,SCRIPT.get(sc,"und"),"script" if sc in SCRIPT else "unknown-script")
def classify(text,orthography=False):
    bounded(text)
    off=offsets(text); bd=boundaries(text,off)
    cs=[cluster_class(text,a,b) for a,b in zip(bd,bd[1:])]
    if orthography:
        # Contiguous same-script word clusters; punctuation is a hard boundary.
        # No language prediction from these cues: only an explicit abstention.
        i=0
        while i<len(cs):
            j=i+1
            lang=cs[i].language
            if lang in ("ru","he"):
                while j<len(cs) and cs[j].language==lang and cs[j].evidence=="script":j+=1
                s=text[cs[i].a:cs[j-1].b]
                chars=CYR_DISTINCT if lang=="ru" else YID_DISTINCT
                if any(ch in chars for ch in s):
                    for k in range(i,j):
                        c=cs[k];cs[k]=Cluster(c.a,c.b,"und","orthographic-abstention")
            i=j
    return off,bd,cs
def tag(x):
    # Deliberately limited BCP47 syntax for research, not full registry parser.
    if not isinstance(x,str) or len(x)>63 or not re.fullmatch(r"[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*",x):
        return None
    y=x.split("-")[0].lower()
    return "he" if y=="iw" else y
@dataclass(frozen=True)
class Hint:
    start:int
    end:int
    unit:str
    lang:str
    revision:int
    provenance:str="exact"
@dataclass(frozen=True)
class Voice:
    lang:str
    provider:str
    identity:str
    rate:int
    available:bool=True
    offline:bool=True
@dataclass(frozen=True)
class Profile:
    mode:str="auto"
    default:str="en"
    fallback:str|None="en"
    voices:tuple=(Voice("en","synthetic","EN-ID",0),Voice("he","synthetic","HE-ID",2),Voice("ru","synthetic","RU-ID",-2))
    generation:int=1
def resolved(profile,wanted):
    def select(lang):
        matches=[v for v in profile.voices if v.lang==lang and v.available and v.offline]
        if len(matches)!=1:return None
        v=matches[0]
        if not v.identity or not -10<=v.rate<=10:return None
        return v
    voice=select(wanted)
    if voice:return voice,"selected"
    if profile.fallback is not None:
        voice=select(profile.fallback)
        if voice:return voice,"fallback"
    return None,"unavailable"
def plan(text,profile=Profile(),hints=(),revision=1,manual=None,sensitivity="ordinary",orthography=False,literals=()):
    # Reject protected or unknown before encoding, segmentation or metadata reads.
    if sensitivity!="ordinary":return {"status":"redacted","spans":[]}
    if profile.mode not in ("auto","metadata","off"):raise ValueError("mode")
    if len(profile.voices)>3 or len({v.lang for v in profile.voices})!=len(profile.voices):raise ValueError("voice inventory")
    if len(hints)>MAX_HINTS or len(literals)>MAX_HINTS:raise ValueError("hint budget")
    bounded(text)
    if not text:return {"status":"empty","spans":[]}
    if profile.mode=="off":
        off=offsets(text);bd=[0,len(text)];cs=[Cluster(0,len(text),"und","off")]
    elif profile.mode=="metadata":
        off=offsets(text);bd=boundaries(text,off)
        cs=[Cluster(a,b,"und","neutral") for a,b in zip(bd,bd[1:])]
    else:
        off,bd,cs=classify(text,orthography)
    bset=set(bd); diagnostics=[]
    idx={u:{o[i]:o[0] for o in off} for u,i in (("scalar",0),("utf8",1),("utf16",2))}
    valid=[]
    if profile.mode!="off":
        for h in hints:
            m=idx.get(h.unit,{})
            a=m.get(h.start);b=m.get(h.end);lang=tag(h.lang)
            if h.revision!=revision or a not in bset or b not in bset or a>=b or not lang or h.provenance not in ("exact","inherited"):
                diagnostics.append("invalid-hint");continue
            valid.append((a,b,lang,h.provenance))
        # Conflicting overlap of same provenance invalidates both affected hints.
        bad=set()
        for i,(a,b,l,p) in enumerate(valid):
            for j in range(i+1,len(valid)):
                x,y,k,q=valid[j]
                if p==q and l!=k and max(a,x)<min(b,y):
                    bad.update((i,j))
        if bad:diagnostics.append("overlapping-hints")
        valid=[h for i,h in enumerate(valid) if i not in bad]
    literal_ranges=[]
    if profile.mode=="auto":
        # Conservative syntax only, caller may identify other semantic code.
        for a,b in list(literals)+[(m.start(),m.end()) for m in LITERAL.finditer(text)]:
            if a in bset and b in bset and a<b:literal_ranges.append((a,b))
            else:diagnostics.append("invalid-literal")
    if len(literal_ranges)>MAX_HINTS:raise ValueError("literal budget")
    rows=[]
    override=tag(manual)
    if manual is not None and override not in LANG:diagnostics.append("invalid-manual");override=None
    for c in cs:
        exact=next((l for a,b,l,p in valid if p=="exact" and a<=c.a and c.b<=b),None)
        inherit=next((l for a,b,l,p in valid if p=="inherited" and a<=c.a and c.b<=b),None)
        lang=c.language;ev=c.evidence
        if profile.mode=="off":lang="und";ev="off";wanted=profile.default
        elif override:lang=override;ev="manual";wanted=override
        elif profile.mode=="metadata":
            lang=exact or inherit or "und";ev="exact" if exact else "inherited" if inherit else "metadata-default"
            wanted=lang if lang!="und" else profile.default
        elif exact and exact not in LANG:
            lang=exact;ev="unsupported-tag";wanted=lang
        elif exact and ev=="unknown-script":
            lang="und";ev="conflicting-unknown";wanted=None
        elif exact and (lang==exact or ev in ("neutral","orthographic-abstention")):
            lang=exact;ev="exact";wanted=lang
        elif lang in LANG:
            if exact and exact!=lang:ev="script-conflict"
            elif inherit and inherit!=lang:ev="script-over-inherited"
            wanted=lang
        elif ev=="neutral":
            lang="und";ev="neutral";wanted=None
        else:wanted=None
        if profile.mode=="auto" and not override and not exact and any(a<=c.a and c.b<=b for a,b in literal_ranges):
            lang="und";ev="literal";wanted=None
        rows.append([c.a,c.b,lang,ev,wanted])
    # Neutral/literal gets previous strong route or next strong route if leading;
    # unknown/abstained strong text MUST NOT be relabeled as a known language.
    nxt=next((l for _,_,l,p in valid if p=="inherited"),profile.default)
    following=[None]*len(rows)
    for i in range(len(rows)-1,-1,-1):
        following[i]=nxt
        if rows[i][4] in LANG:nxt=rows[i][4]
    prev=None
    spans=[]
    for i,(a,b,lang,ev,wanted) in enumerate(rows):
        if wanted is None and ev in ("neutral","literal"):
            wanted=prev or following[i] or profile.default
        elif wanted is None:wanted="und"
        if lang in LANG and ev not in ("neutral","literal","metadata-default","off"):prev=wanted
        voice,status=resolved(profile,wanted)
        item={"start":list(off[a]),"end":list(off[b]),"hypothesis":lang,"evidence":ev,"requested_route":wanted,
              "effective_voice":voice.identity if voice else None,"effective_lang":voice.lang if voice else None,
              "rate":voice.rate if voice else None,"resolution":status}
        # Coalesce equal semantic and native routing identity, retaining distinction of unknown.
        if spans and all(spans[-1][k]==v for k,v in item.items() if k not in ("start","end")):
            spans[-1]["end"]=item["end"]
        else:
            spans.append(item)
            if len(spans)>MAX_EVIDENCE:raise ValueError("evidence budget; fragment at safe original boundary")
    native=[]
    for s in spans:
        # Evidence segmentation is not a reason to restart synthesis.
        n={k:s[k] for k in ("start","end","effective_voice","effective_lang","rate")}
        if native and all(native[-1][k]==v for k,v in n.items() if k not in ("start","end")):
            native[-1]["end"]=n["end"]
        else:
            native.append(n)
            if len(native)>MAX_SPANS:raise ValueError("native span budget; fragment at safe original boundary")
    return {"status":"planned","spans":spans,"native_runs":native,"diagnostics":sorted(set(diagnostics)),"profile_generation":profile.generation}
