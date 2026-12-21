# copy the synthetic home and move each session file into this week (2026-12-15..21); add a cost to some
import json, os, re, shutil, sys, datetime as dt
src, dst = '/tmp/tsr/home', '/tmp/tsr/home2'
shutil.rmtree(dst, ignore_errors=True); shutil.copytree(src, dst)
files = sorted(p for p in (os.path.join(r, f) for r, _, fs in os.walk(dst) for f in fs) if p.endswith('.jsonl'))
ts = re.compile(r'"(timestamp)":"(\d{4}-\d\d-\d\dT[^"]+)"')
for i, p in enumerate(files):
    s = open(p, encoding='utf-8').read()
    m = ts.search(s)
    if not m:
        continue
    first = dt.datetime.fromisoformat(m.group(2).replace('Z', '+00:00'))
    day = 15 + i % 7
    hour = 1 + (i * 5) % 12
    if day == 21:  # today: keep every session well before the shot time (~10:40 UTC)
        hour = min(hour, 7)
    target = dt.datetime(2026, 12, day, hour, (i * 17) % 60, tzinfo=dt.timezone.utc)
    d = target - first
    last0 = max(dt.datetime.fromisoformat(x.replace('Z', '+00:00')) for x in [mm[1] for mm in ts.findall(s)])
    cutoff = dt.datetime(2026, 12, 21, 9, 30, tzinfo=dt.timezone.utc)  # a while before the shot
    if last0 + d > cutoff:
        d -= (last0 + d) - cutoff
    s = ts.sub(lambda mm: '"timestamp":"%s"' % (dt.datetime.fromisoformat(mm.group(2).replace('Z', '+00:00')) + d).strftime('%Y-%m-%dT%H:%M:%S.000Z'), s)
    if '/.claude/' in p and '"cost-state"' not in s and '/subagents/' not in p and i % 3 != 2:
        sid = re.search(r'"sessionId":"([^"]+)"', s)
        if sid:
            s = s.rstrip('\n') + '\n' + json.dumps({'sessionId': sid.group(1), 'totalCostUSD': round(0.15 + (i * 0.37) % 2.4, 2), 'type': 'cost-state'}) + '\n'
    open(p, 'w', encoding='utf-8').write(s)
    # the file was last written at its last record, as a real finished session would be
    last = max(dt.datetime.fromisoformat(x.replace('Z', '+00:00')) for x in ts.findall(s) and [mm[1] for mm in ts.findall(s)])
    os.utime(p, (last.timestamp(), last.timestamp()))
    # sums files would now be wrong; drop them
for r, _, fs in os.walk(dst):
    for f in fs:
        if f == 'SHA256SUMS':
            os.remove(os.path.join(r, f))
print(len(files), 'files shifted')
