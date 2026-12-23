"""The B2 mocks' synthetic week (data_b2.WEEK) written as session files, for screenshots of what was
built. python3 sessions_b2.py OUTHOME [STRIP_JSONL]

OUTHOME gets .claude/projects, .codex/sessions and .pi/agent/sessions as the harnesses lay them
out. Each turn and round of WEEK becomes records at those times: the model's part first, then a
look, an edit and a test (a failed round's test exits non-zero; a 子代理 round starts a subagent).
The B1 session (把配置加载改成分层的) is STRIP_JSONL (fixtures-gen --strip) copied in when given.
Nothing here is from a real session. Times are 2026-12-06..12 in +08:00; set TSCOPE_NOW to
2026-12-12T21:45:00+08:00 when looking at it.
"""
import datetime as dt
import json
import os
import shutil
import sys
import uuid

sys.path.insert(0, os.path.dirname(__file__))
from data_b2 import WEEK  # noqa: E402

TZ = dt.timezone(dt.timedelta(hours=8))
FILES = {'shop-api': ['src/orders/list.rs', 'src/config/mod.rs', 'tests/api.rs'],
         'web-console': ['src/pages/Settings.tsx', 'src/charts/index.ts', 'src/theme.css'],
         'infra-scripts': ['backup.sh', 'nginx/sites.conf', 'deploy.sh'],
         'ml-eval': ['eval/run.py', 'eval/metrics.py', 'eval/report.py'],
         'notes-site': ['src/index.astro', 'src/rss.ts', 'src/lazy.ts']}


def test_run(proj, f, bad, n):
    """A test command, what it printed and its exit code; a failed run names what failed."""
    if proj == 'shop-api':
        pkg = {'src/orders/list.rs': 'orders', 'src/config/mod.rs': 'config'}.get(f)
        cmd = f'cargo test -p {pkg}' if pkg else 'cargo test'
        crate = pkg or 'api'
        names = ['list::tests::first_page', 'list::tests::cursor_roundtrip', 'list::tests::empty_table',
                 'list::tests::cursor_after_delete', 'list::tests::page_size_cap']
        lines = [f'   Compiling shop-{crate} v0.4.0 (/work/shop-api/crates/{crate})',
                 '    Finished `test` profile [unoptimized + debuginfo] target(s) in 9.81s',
                 f'     Running unittests src/lib.rs (target/debug/deps/shop_{crate}-3f9c)', '', f'running {12 + n % 5} tests']
        lines += [f'test {t} ... ' + ('FAILED' if bad and t.endswith('after_delete') else 'ok') for t in names]
        total = 12 + n % 5
        if bad:
            lines += ['', 'failures:', '', '---- list::tests::cursor_after_delete stdout ----',
                      "thread 'list::tests::cursor_after_delete' panicked at src/list.rs:88:9:",
                      'assertion `left == right` failed', '',
                      f'test result: FAILED. {total - 1} passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s']
        else:
            lines += ['', f'test result: ok. {total} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s']
        return cmd, '\n'.join(lines), 101
    if proj == 'ml-eval':
        total = 16 + n % 4
        if bad:
            out = ['.' * 9 + 'F' + '.' * (total - 10) + '  [100%]', '=' * 20 + ' FAILURES ' + '=' * 20, '_' * 10 + ' test_ci ' + '_' * 10,
                   '    def test_ci():', '>       assert ci(xs) == (0.41, 0.47)', 'E       AssertionError: assert (0.40, 0.47) == (0.41, 0.47)',
                   'eval/test_metrics.py:31: AssertionError', 'FAILED eval/test_metrics.py::test_ci - AssertionError',
                   f'1 failed, {total - 1} passed in 2.31s']
        else:
            out = ['.' * total + '  [100%]', f'{total} passed in 2.07s']
        return 'pytest -q', '\n'.join(out), 1
    if proj == 'infra-scripts':
        out = ['shellcheck backup.sh deploy.sh', 'bash tests/run.sh', 'ok   backup keeps 30 days',
               ('FAIL deploy dry-run prints the plan' if bad else 'ok   deploy dry-run prints the plan')]
        if bad:
            out.append('make: *** [Makefile:4: check] Error 1')
        return 'make check', '\n'.join(out), 2
    # web-console, notes-site: vitest
    out = [f'> {proj}@1.0.0 test', '> vitest run', '', f' ✓ src/a.test.ts ({5 + n % 3} tests) 41ms']
    if bad:
        out += [' × src/b.test.ts (5 tests | 1 failed) 23ms', '   × keeps the last label', "     → expected '12月' to be '12月12日'",
                '', ' Test Files  1 failed | 1 passed (2)', f'      Tests  1 failed | {9 + n % 3} passed ({10 + n % 3})']
    else:
        out += [' ✓ src/b.test.ts (5 tests) 23ms', '', ' Test Files  2 passed (2)', f'      Tests  {10 + n % 3} passed ({10 + n % 3})']
    return 'npm test', '\n'.join(out), 1


def ms(day, sec):
    """Milliseconds since the epoch of second `sec` of 2026-12-`day` in +08:00."""
    t = dt.datetime(2026, 12, day, tzinfo=TZ) + dt.timedelta(seconds=sec)
    return int(t.timestamp() * 1000)


def iso(m):
    return dt.datetime.fromtimestamp(m / 1000, dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%S.%f')[:-3] + 'Z'


def plan(s, i):
    """The session as (ms, what, payload) moments: prompt / think / text / call / result."""
    proj = s['project']
    out = []
    for ti, t in enumerate(s['turns']):
        prompt = s['title'] if ti == 0 else ['再看一下边界情况', '测试再跑一遍', '把注释也改一下', '提交前整理一下',
                                             '还有一处没改到'][(ti + i) % 5]
        if s.get('corrected') and ti == 1:
            out.append((ms(s['day'], t['start']) - 4000, 'interrupt', None))
            prompt = '不对，不是这样，先别改测试'
        out.append((ms(s['day'], t['start']), 'prompt', prompt))
        for ri, (rs, re_, summ, verdict, nsteps) in enumerate(t['rounds']):
            a, d = ms(s['day'], rs), (re_ - rs) * 1000
            f = FILES[proj][(ri + ti) % 3]
            out.append((a + int(d * .15), 'think', None))
            if '子代理' in summ:
                out.append((a + int(d * .25), 'call', ('Agent', {'description': '找出所有读配置的地方', 'prompt': '找出所有读配置的地方，报告文件和行',
                                                                 'subagent_type': 'general-purpose'})))
                out.append((a + int(d * .85), 'result', ('找到 6 处，都在 src/ 下。', False, {'status': 'completed', 'agentId': f'a{i:02d}{ti}{ri}', 'totalDurationMs': int(d * .6)})))
            else:
                out.append((a + int(d * .25), 'call', ('Read', {'file_path': f'/work/{proj}/{f}'})))
                out.append((a + int(d * .3), 'result', (f'(内容 {40 + ri * 7} 行)', False, None)))
                out.append((a + int(d * .45), 'call', ('Edit', {'file_path': f'/work/{proj}/{f}', 'old_string': 'old', 'new_string': 'new'})))
                out.append((a + int(d * .5), 'result', (f'The file /work/{proj}/{f} has been updated.', False, None)))
            out.append((a + int(d * .6), 'text', f'第 {ri + 1} 轮：{summ}。'))
            bad = bool(verdict and verdict.startswith('✗'))
            cmd, body, code = test_run(proj, f, bad, i + ti + ri)
            out.append((a + int(d * .65), 'call', ('Bash', {'command': cmd, 'description': 'Run tests'})))
            out.append((a + int(d * .95), 'result', ((f'Exit code {code}\n{body}' if bad else body), bad, {'stdout': body, 'stderr': '', 'interrupted': False})))
        out.append((ms(s['day'], t['end']), 'text', '这一回合做完了。'))
    return out


def claude(s, i, home):
    sid = str(uuid.UUID(int=0xb2_0000 + i))
    cwd = f'/work/{s["project"]}'
    lines, n = [], [0]

    def base(kind, m):
        n[0] += 1
        return {'type': kind, 'uuid': f'u{i:02d}{n[0]:05d}', 'sessionId': sid, 'cwd': cwd, 'gitBranch': 'main',
                'isSidechain': False, 'timestamp': iso(m)}

    lines.append({'type': 'ai-title', 'aiTitle': s['title'], 'sessionId': sid})
    calls = []
    msg = 0
    for m, what, p in plan(s, i):
        if what == 'prompt':
            r = base('user', m)
            r['message'] = {'role': 'user', 'content': p}
        elif what == 'interrupt':
            r = base('user', m)
            r['message'] = {'role': 'user', 'content': [{'type': 'text', 'text': '[Request interrupted by user]'}]}
        elif what in ('think', 'text', 'call'):
            msg += 1
            r = base('assistant', m)
            usage = {'input_tokens': 900 + msg * 13 % 400, 'output_tokens': 300 + msg * 7 % 200, 'cache_read_input_tokens': 18000,
                     'cache_creation_input_tokens': 0}
            if what == 'think':
                c = [{'type': 'thinking', 'thinking': '', 'signature': 'c2ln'}]
            elif what == 'text':
                c = [{'type': 'text', 'text': p}]
            else:
                cid = f'toolu_{i:02d}{msg:05d}'
                calls.append(cid)
                c = [{'type': 'tool_use', 'id': cid, 'name': p[0], 'input': p[1]}]
            r['message'] = {'id': f'msg_{i:02d}{msg:05d}', 'role': 'assistant', 'model': 'claude-synthetic-1', 'content': c, 'usage': usage}
        else:
            r = base('user', m)
            content, err, extra = p
            r['message'] = {'role': 'user', 'content': [{'type': 'tool_result', 'tool_use_id': calls[-1], 'is_error': err, 'content': content}]}
            if extra:
                r['toolUseResult'] = extra
        lines.append(r)
    if s['cost'] is not None:
        lines.append({'type': 'cost-state', 'totalCostUSD': s['cost'], 'sessionId': sid})
    d = os.path.join(home, '.claude/projects', '-work-' + s['project'])
    os.makedirs(d, exist_ok=True)
    p = os.path.join(d, sid + '.jsonl')
    with open(p, 'w', encoding='utf-8') as f:
        f.writelines(json.dumps(r, ensure_ascii=False) + '\n' for r in lines)
    return p


def codex(s, i, home):
    tid = str(uuid.UUID(int=0xc0_0000 + i))
    pl = plan(s, i)
    first = pl[0][0]
    day = dt.datetime.fromtimestamp(first / 1000, dt.timezone.utc)
    d = os.path.join(home, '.codex/sessions', day.strftime('%Y/%m/%d'))
    os.makedirs(d, exist_ok=True)
    p = os.path.join(d, f'rollout-{day.strftime("%Y-%m-%dT%H-%M-%S")}-{tid}.jsonl')
    lines = [{'timestamp': iso(first), 'type': 'session_meta', 'payload': {'id': tid, 'cwd': f'/work/{s["project"]}', 'thread_source': 'user'}}]
    order, k, total = 0, 0, int(s['tokens'] * 1e6)
    last_call = None
    n_calls = sum(1 for _, w, _ in pl if w in ('think', 'text', 'call'))
    for m, what, x in pl:
        if what == 'prompt':
            lines.append({'timestamp': iso(m), 'type': 'response_item', 'metadata': {'user_input_order': order},
                          'payload': {'type': 'message', 'role': 'user', 'content': [{'type': 'input_text', 'text': x}]}})
            order += 1
        elif what == 'interrupt':
            lines.append({'timestamp': iso(m), 'type': 'event_msg', 'payload': {'type': 'turn_aborted', 'reason': 'interrupted'}})
        elif what in ('think', 'text', 'call'):
            if what == 'think':
                item = {'type': 'reasoning', 'summary': [], 'encrypted_content': 'abcd'}
            elif what == 'text':
                item = {'type': 'message', 'role': 'assistant', 'content': [{'type': 'output_text', 'text': x}]}
            else:
                k += 1
                last_call = x
                cmd = x[1].get('command') or ('apply_patch' if x[0] == 'Edit' else f'cat {x[1].get("file_path", "")}')
                item = {'type': 'custom_tool_call', 'call_id': f'c{k}', 'name': 'exec', 'input': f"tools.exec_command({{cmd: '{cmd}'}})"}
            lines.append({'timestamp': iso(m), 'type': 'response_item', 'payload': item})
            lines.append({'timestamp': iso(m), 'type': 'token_usage_record', 'payload': {'usage': {
                'input_tokens': total // n_calls * 9 // 10, 'cached_input_tokens': 0, 'output_tokens': total // n_calls // 10}}})
        else:
            content, err, _ = x
            if last_call[0] == 'Edit':
                f = last_call[1]['file_path'].split('/work/' + s['project'] + '/')[-1]
                work = {'type': 'FileChange', 'id': f'w{k}', 'changes': {f: {'type': 'update', 'unified_diff': '--- a\n+++ b\n-old\n+new'}}, 'status': 'completed'}
            else:
                cmd = last_call[1].get('command') or f'cat {last_call[1].get("file_path", "")}'
                work = {'type': 'CommandExecution', 'id': f'w{k}', 'command': ['bash', '-lc', cmd], 'exit_code': 1 if err else 0,
                        'status': 'failed' if err else 'completed', 'aggregated_output': content}
            lines.append({'timestamp': iso(m), 'type': 'event_msg', 'payload': {'type': 'item_completed', 'item': work}})
            lines.append({'timestamp': iso(m), 'type': 'response_item', 'payload': {'type': 'custom_tool_call_output', 'call_id': f'c{k}', 'output': [{'type': 'text', 'text': content}]}})
    with open(p, 'w', encoding='utf-8') as f:
        f.writelines(json.dumps(r, ensure_ascii=False) + '\n' for r in lines)
    return p


def pi(s, i, home):
    sid = str(uuid.UUID(int=0x91_0000 + i))
    pl = plan(s, i)
    d = os.path.join(home, '.pi/agent/sessions', '--work-' + s['project'] + '--')
    os.makedirs(d, exist_ok=True)
    first = pl[0][0]
    p = os.path.join(d, dt.datetime.fromtimestamp(first / 1000, dt.timezone.utc).strftime('%Y-%m-%dT%H-%M-%S-000Z') + f'_{sid}.jsonl')
    lines = [{'type': 'session', 'version': 3, 'id': sid, 'timestamp': iso(first), 'cwd': f'/work/{s["project"]}'}]
    parent = None
    n = [0]

    def add(m, message, extra=None):
        nonlocal parent
        n[0] += 1
        eid = f'{i:02x}{n[0]:06x}'
        r = {'type': 'message', 'id': eid, 'parentId': parent, 'timestamp': iso(m), 'message': dict(message, timestamp=m)}
        if extra:
            r.update(extra)
        lines.append(r)
        parent = eid

    lines.append({'type': 'session_info', 'id': f'{i:02x}info', 'parentId': None, 'timestamp': iso(first), 'name': s['title']})
    parent = f'{i:02x}info'
    n_msgs = sum(1 for _, w, _ in pl if w in ('think', 'text', 'call'))
    each = (s['cost'] or 0) / max(n_msgs, 1)
    k = 0
    for m, what, x in pl:
        if what == 'prompt':
            add(m, {'role': 'user', 'content': x})
        elif what == 'interrupt':
            continue
        elif what in ('think', 'text', 'call'):
            if what == 'think':
                c = [{'type': 'thinking', 'thinking': '先想一下。', 'thinkingSignature': 'sig'}]
            elif what == 'text':
                c = [{'type': 'text', 'text': x}]
            else:
                k += 1
                name = {'Read': 'read', 'Edit': 'edit', 'Bash': 'bash', 'Agent': 'bash'}[x[0]]
                args = {'command': x[1]['command']} if name == 'bash' and 'command' in x[1] else {'path': x[1].get('file_path', 'x')}
                c = [{'type': 'toolCall', 'id': f't{k}', 'name': name, 'arguments': args}]
            usage = {'input': 900, 'output': 300, 'cacheRead': 18000, 'cacheWrite': 0, 'totalTokens': 19200}
            if s['cost'] is not None:
                usage['cost'] = {'input': 0, 'output': 0, 'cacheRead': 0, 'cacheWrite': 0, 'total': round(each, 6)}
            add(m, {'role': 'assistant', 'content': c, 'api': 'anthropic-messages', 'provider': 'anthropic', 'model': 'claude-synthetic-1',
                    'usage': usage, 'stopReason': 'toolUse' if what == 'call' else 'stop'})
        else:
            content, err, _ = x
            add(m, {'role': 'toolResult', 'toolCallId': f't{k}', 'toolName': 'bash', 'content': [{'type': 'text', 'text': content}], 'isError': err})
    with open(p, 'w', encoding='utf-8') as f:
        f.writelines(json.dumps(r, ensure_ascii=False) + '\n' for r in lines)
    return p


def main():
    home = sys.argv[1]
    strip = sys.argv[2] if len(sys.argv) > 2 else None
    shutil.rmtree(home, ignore_errors=True)
    os.makedirs(home)
    for i, s in enumerate(WEEK):
        if s['title'] == '把配置加载改成分层的':
            if not strip:
                continue
            d = os.path.join(home, '.claude/projects/-work-shop-api')
            os.makedirs(d, exist_ok=True)
            p = os.path.join(d, os.path.basename(strip))
            shutil.copy(strip, p)
            sub = strip[:-len('.jsonl')]
            if os.path.isdir(sub):
                shutil.copytree(sub, p[:-len('.jsonl')])
        else:
            p = {'Claude Code': claude, 'Codex': codex, 'pi': pi}[s['harness']](s, i, home)
        last = ms(s['day'], s['end'])
        os.utime(p, (last / 1000, last / 1000))
        print(('live ' if s.get('live') else '     ') + p)


if __name__ == '__main__':
    main()
