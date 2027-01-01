"""Real local service load and head sampling on three disposable psinodes.
python3 load.py EAST_SOCKET HUB_SOCKET WEST_SOCKET [seconds-per-phase]
Requires ChatBench on the two edges and XPeers on all three. No forwarding.
"""
import http.client
import json
import math
import os
import socket
import statistics
import sys
import threading
import time

nodes = tuple(sys.argv[5:8]) or ("pitnet", "pithub", "pitwest")
assert len(nodes) == 3
reverse = os.getenv('MAJORITY_AT_WEST') == '1'
sockets = sys.argv[1:4]
duration = int(sys.argv[4]) if len(sys.argv)>4 else 36
assert duration >= 20 and len(sockets)==len(set(sockets))==3


class Local(http.client.HTTPConnection):
    def __init__(self, n, service):
        self.path = sockets[n]
        super().__init__(service+"."+nodes[n]+".localhost",timeout=3)
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(3)
        self.sock.connect(self.path)
    def read(self,index=None):
        if index is None:
            self.request("GET","/channels")
        else:
            self.request("POST","/poll",index.to_bytes(2,"little"),
                         {"Content-Type":"application/octet-stream"})
        res=self.getresponse()
        body=res.read()
        if res.status != 200:
            raise RuntimeError((res.status, body[:70]))
        return (int(res.getheader("Psibase-Block")),res.getheader("Psibase-Block-Id"),json.loads(body))


def count(n):
    return {l["socket"]:[int(l[k]) for k in ("tx","rx","dropped")] for l in Local(n,"x-peers").read()[2]}


def stats(xs):
    return [round(f(xs),2) for f in (statistics.median,lambda a: sorted(a)[math.ceil(.95*len(a))-1],max)] if xs else []


def phase(load):
    start=time.monotonic()+.15
    end=start+duration
    before=list(map(count,range(3)))
    heads=[{} for _ in nodes]
    polls=[[],[],[]]
    errors=[]
    def worker(n,first=0,size=0):
        c=Local(n,"chatbench" if size else "x-peers")
        step=3.3/size if size else .020
        due=start
        i=0
        while due<end:
            time.sleep(max(0,due-time.monotonic()))
            now=time.monotonic()
            if now>=end:
                break
            try:
                index=first+(i*137)%size if size else None
                # Spread 33 paired endpoints per site across the polling cycle.
                # Drain in-flight synthetic 2 kB signals before taking the total.
                send=size and i>=size and 9<now-start<duration-7 and (index-1)%400 in range(2,100,3)
                h,block,body=c.read(index+512*(1+i//size%120) if send else index)
                at=time.monotonic()
                if size:
                    polls[n].append((at-start,body[0],(at-now)*1000,send,body[1]))
                else:
                    heads[n].setdefault(h,(block,at))
            except Exception as e:
                errors.append(str(e))
                c.close()
            i+=1
            due=max(now-step,due+step)
        c.close()
    args=[(0,),(1,),(2,)]
    if load:
        args += [(2,1,400),(0,401,100)] if reverse else [(0,1,400),(2,401,100)]
    workers=[threading.Thread(target=worker,args=a) for a in args]
    for w in workers:
        w.start()
    for w in workers:
        w.join()
    after=list(map(count,range(3)))
    keys=sorted(set.intersection(*map(set,heads)))
    assert len(keys)>2
    missed=sorted(set(range(keys[0],keys[-1]+1))-set(keys))
    assert all(len({x[h][0] for x in heads})==1 for h in keys)
    result={"majority":nodes[2 if reverse else 0],"load":load,"seconds":duration,"heights":[keys[0],keys[-1]],"common_advances":len(keys)-1, "missing_samples": missed,
            "errors":len(errors),"example":errors[:1],"nodes":{}}
    for n,name in enumerate(nodes):
        a=heads[n]
        observed=[1000*(a[h][1]-heads[0][h][1]) for h in keys[1:]]
        r={"lag_ms":stats(observed),
           "interval_ms":stats([1000*(a[h][1]-a[h-1][1]) for h in keys[1:] if h-1 in a]),
           "channel_tx_rx_drops":{k:[b-a for a,b in zip(before[n][k],v)] for k,v in after[n].items()}}
        if polls[n]:
            r.update(polls=len(polls[n]),poll_ms=stats([x[2] for x in polls[n]]),
                     signals_sent=sum(x[3] for x in polls[n]),signals_read=sum(x[4] for x in polls[n]),
                     max_members=max(x[1] for x in polls[n]),
                     last_ten_min_members=min(x[1] for x in polls[n] if x[0]>duration-10),
                     first_full_s=next((round(t,2) for t,m,*_ in polls[n] if m==500),None))
        result["nodes"][name]=r
    print(json.dumps(result),flush=True)
    assert not missed, 'Sample gap. Compare accepted block logs on the two followers.'
    assert not errors
    if load:
        assert all(result['nodes'][nodes[n]]['last_ten_min_members']==500 for n in (0,2))


phase(False)
phase(True)
