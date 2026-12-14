# Prints one browser context's page events and the server's events for its connections as one timeline.
# Run: python3 timeline.py <probe-log.jsonl> <context id> [from HH:MM:SS] [to HH:MM:SS]
# Page times are moved onto the server's clock by the median skew of the promptly answered pings.
import json,sys,statistics
rows=[json.loads(l) for l in open(sys.argv[1])]
ctx=sys.argv[2]; t0=sys.argv[3] if len(sys.argv)>3 else ""; t1=sys.argv[4] if len(sys.argv)>4 else "9"
conns={r["conn"] for r in rows if r.get("ctx")==ctx}
sk=[r["skew"] for r in rows if r["ev"]=="pong" and r["conn"] in conns and r["ms"]<500]
skew=statistics.median(sk) if sk else 0
print("skew(ms, server minus page)",skew, "conns",sorted(conns))
out=[]
for r in rows:
    if r["ev"]=="page" and r["ctx"]==ctx:
        d={k:v for k,v in r.items() if k not in("ev","conn","ctx","where","load","w","m","srv","t","ua","seq","kind","order")}
        out.append((r["w"]+skew, r["seq"], "P c%s %s %s"%(r["conn"],r["kind"],json.dumps(d)[:230])))
    elif r.get("conn") in conns and r["ev"]!="page":
        if r["ev"]=="pong" and r["ms"]<1000: 
            out.append((r["srv"],0,None)); continue
        d={k:v for k,v in r.items() if k not in("ev","conn","ctx","where","load","srv","t","ua","host","origin")}
        out.append((r["srv"],0,"S c%s %s %s"%(r["conn"],r["ev"],json.dumps(d)[:200])))
out.sort(key=lambda x:(x[0],x[1]))
import datetime
pend=0;first=None;last=None
def flushp():
    global pend,first,last
    if pend: print("   ... %d prompt pongs %s..%s"%(pend,first,last))
    pend=0
for ts,_,s in out:
    hh=datetime.datetime.fromtimestamp(ts/1000, datetime.timezone.utc).strftime("%H:%M:%S.%f")[:-3]
    if not (t0<=hh<=t1): continue
    if s is None:
        if not pend: first=hh
        pend+=1; last=hh; continue
    flushp(); print(hh,s)
flushp()
