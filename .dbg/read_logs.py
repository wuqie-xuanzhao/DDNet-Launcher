import urllib.request
import json

logs = json.loads(urllib.request.urlopen('http://127.0.0.1:7777/logs').read())
base = logs[0]['ts']
for l in logs:
    rel = (l['ts'] - base) / 1000.0
    print(f"{rel:7.3f}s [{l['hypothesisId']}] {l['location']}: {l['msg']}")
