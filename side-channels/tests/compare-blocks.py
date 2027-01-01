"""Compare independently logged block IDs and local arrival times for the same heights."""
from datetime import datetime
import math
import json
import re
import statistics
import sys


def read_log(path):
    entries = {}
    with open(path) as stream:
        for line in stream:
            m = re.match(r'\[([^\]]+)Z\].*Accepted block ([0-9a-fA-F]{64})',line)
            if m:
                h = m.group(2).lower()
                entries[int(h[:8],16)] = (h, datetime.fromisoformat(m.group(1)))
    return entries


def times(values):
    return [round(statistics.median(values),2),
            sorted(values)[math.ceil(.95*len(values))-1],max(values)]


def compare(lo, hi, x, y):
    heights = list(range(lo+1,hi+1))
    assert heights and all(x[i][0] == y[i][0] for i in heights)
    delay = [round((y[i][1]-x[i][1]).total_seconds()*1000,2) for i in heights]
    intervals = [round((y[i][1]-y[i-1][1]).total_seconds()*1000,2) for i in heights]
    return dict(matching_accepted_ids=len(heights),first=lo+1,last=hi,
                between_followers_ms=times(delay),last_follower_interval_ms=times(intervals))


if __name__ == '__main__':
    x, y = map(read_log,sys.argv[1:3])
    for arg in sys.argv[3:]:
        lo, hi = map(int, arg.split('-'))
        print(json.dumps(compare(lo,hi,x,y)))
