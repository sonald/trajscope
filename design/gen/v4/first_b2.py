"""The 第一次打开 shot's synthetic home (b2-first): the B2 week (sessions_b2.py) plus older sessions,
so each folder has months of history. python3 first_b2.py OUTHOME [STRIP_JSONL]

The older sessions are copies of the week's own files moved back in time: every timestamp in them
shifted by whole days, the session id replaced, the file named and dated as its harness would.
Claude Code from 2025-04, Codex from 2025-09, pi from 2026-06, 3 to 15 a month. Nothing here is from
a real session.
"""
import datetime as dt
import os
import re
import subprocess
import sys
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
ISO = re.compile(r'(20\d\d-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)Z')
MS = re.compile(r'\b(17\d{11})\b')
UUID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}')
# Sessions a month, oldest first, from each harness's first month to 2026-11.
FROM = {'claude': (2025, 4), 'codex': (2025, 9), 'pi': (2026, 6)}
SHAPE = [3, 4, 4, 5, 4, 5, 1, 2, 5, 3, 5, 1, 3, 2, 3, 3, 1, 2, 3, 5]


def months(y, m):
    while (y, m) <= (2026, 11):
        yield y, m
        y, m = (y + 1, 1) if m == 12 else (y, m + 1)


def shifted(text, days):
    d = dt.timedelta(days=days)

    def iso(mo):
        t = dt.datetime.strptime(mo.group(1)[:19], '%Y-%m-%dT%H:%M:%S') - d
        frac = mo.group(1)[19:]
        return t.strftime('%Y-%m-%dT%H:%M:%S') + frac + 'Z'

    def ms(mo):
        v = int(mo.group(1))
        # Only times in the week (Dec 2026): other long numbers stay.
        return str(v - days * 86_400_000) if 1_796_000_000_000 <= v <= 1_799_000_000_000 else mo.group(1)

    return MS.sub(ms, ISO.sub(iso, text))


def main():
    home = sys.argv[1]
    subprocess.run([sys.executable, os.path.join(HERE, 'sessions_b2.py')] + sys.argv[1:], check=True,
                   stdout=subprocess.DEVNULL)
    week = {'claude': [], 'codex': [], 'pi': []}
    for root, dirs, files in os.walk(home):
        # A subagent's files stay with the week's session.
        dirs[:] = [x for x in dirs if x != 'subagents']
        for f in files:
            p = os.path.join(root, f)
            if not f.endswith('.jsonl'):
                continue
            week['claude' if '/.claude/' in p else 'codex' if '/.codex/' in p else 'pi'].append(p)
    for k in week:
        week[k].sort()
    n = 0
    for k, (y0, m0) in FROM.items():
        for mi, (y, m) in enumerate(months(y0, m0)):
            for j in range(3 * SHAPE[(mi + len(k)) % len(SHAPE)] if k != 'pi' else 2 + mi % 3):
                src = week[k][(mi * 3 + j) % len(week[k])]
                text = open(src, encoding='utf-8').read()
                day = 1 + (j * 7) % 27
                when = dt.datetime(y, m, day, 8 + j % 12, 0, tzinfo=dt.timezone.utc)
                days = (dt.datetime(2026, 12, 10, tzinfo=dt.timezone.utc) - when).days
                old_id = UUID.search(os.path.basename(src)).group(0) if UUID.search(os.path.basename(src)) else None
                new_id = str(uuid.UUID(int=0xf1_0000_0000 + n))
                n += 1
                text = shifted(text, days)
                if old_id:
                    text = text.replace(old_id, new_id)
                if k == 'claude':
                    out = os.path.join(os.path.dirname(src), new_id + '.jsonl')
                elif k == 'codex':
                    stamp = when.strftime('%Y-%m-%dT%H-%M-%S')
                    d = os.path.join(home, '.codex/sessions', when.strftime('%Y/%m/%d'))
                    os.makedirs(d, exist_ok=True)
                    out = os.path.join(d, f'rollout-{stamp}-{new_id}.jsonl')
                else:
                    stamp = when.strftime('%Y-%m-%dT%H-%M-%S-000Z')
                    out = os.path.join(os.path.dirname(src), f'{stamp}_{new_id}.jsonl')
                with open(out, 'w', encoding='utf-8') as fh:
                    fh.write(text)
                end = os.path.getmtime(src) - days * 86400
                os.utime(out, (end, end))
    print(f'{n} older sessions added to {home}')


if __name__ == '__main__':
    main()
