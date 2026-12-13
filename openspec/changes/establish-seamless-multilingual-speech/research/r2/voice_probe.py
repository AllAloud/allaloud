#!/usr/bin/env python3
"""Local installed eSpeak NG probe, stdout PCM only; no playback, installation,
network isolation or Windows claims. Original synthetic samples only.
"""
import io,json,math,subprocess,time,wave,pathlib
D=pathlib.Path(__file__).resolve().parent
SAMPLES={
"en-us":["Please open the document.","The next train leaves at noon.","The selected voice is ready."],
"he":["נא לפתוח את המסמך.","הרכבת הבאה יוצאת בצהריים.","הקול הנבחר מוכן."],
"ru":["Откройте документ, пожалуйста.","Следующий поезд отправляется в полдень.","Выбранный голос готов."]}
def q(x,p):return sorted(x)[max(0,(len(x)*p+99)//100-1)]
def main():
    version=subprocess.check_output(["espeak-ng","--version"],text=True).strip()
    inventory=subprocess.check_output(["espeak-ng","--voices"],text=True).splitlines()
    rates={}
    for v,ss in SAMPLES.items():
        assert any(len(s.split())>1 and s.split()[1]==v for s in inventory)
        trials=[]
        for i in range(30):
            text=ss[i%len(ss)]
            start=time.perf_counter_ns()
            r=subprocess.run(["espeak-ng","-v",v,"-s","175","--stdout","--stdin"],input=text.encode(),capture_output=True,timeout=5,check=True)
            ms=(time.perf_counter_ns()-start)/1e6
            with wave.open(io.BytesIO(r.stdout),"rb") as w:
                channels,rate,width=w.getnchannels(),w.getframerate(),w.getsampwidth()
                pcm=w.readframes(w.getnframes())
                assert channels==1 and width==2 and pcm and len(pcm)%2==0
                energy=sum(x[0]*x[0] for x in __import__("struct").iter_unpack("<h",pcm))/ (len(pcm)//2)
                assert energy>0
                trials.append({"trial":i,"sample":i%len(ss),"process_render_ms":ms,"pcm_bytes":len(pcm),"sample_rate":rate,"pcm_duration_ms":len(pcm)/2/rate*1000,"rms":math.sqrt(energy)})
        ts=[x["process_render_ms"] for x in trials]
        rates[v]={"n":len(ts),"p50_ms":q(ts,50),"p95_ms":q(ts,95),"p99_ms":q(ts,99),"samples":trials}
    out={"version":version,"inventory":[s for s in inventory if len(s.split())>1 and s.split()[1] in SAMPLES],
         "voices":rates,"limits":"Fresh subprocess per trial, warm filesystem likely; process+render to memory, not synthesis-only or audible onset; nonzero PCM not intelligibility. No audio output/listening, Windows, isolation or distribution qualification."}
    print(json.dumps(out,ensure_ascii=False,indent=2))
if __name__=="__main__":main()
