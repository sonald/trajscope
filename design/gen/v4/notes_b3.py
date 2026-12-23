"""A synthetic Claude Code session whose turn has every kind of row that is not the body
(design/v4 b3-states, 对话页：正文以外的行): thinking with text, six reads in a row, an interrupt,
a /model command, a compaction, a broken line, and 35 minutes of nothing before the next turn.
python3 notes_b3.py OUTHOME

Writes OUTHOME/.claude/projects/-work-shop-api/<uuid>.jsonl. Nothing here is from a real
session. Times are 2026-12-12 18:00–18:59 in +08:00.
"""
import datetime as dt
import json
import os
import sys
import uuid

TZ = dt.timezone(dt.timedelta(hours=8))
SID = str(uuid.UUID(int=0xb3_6f00))
CWD = '/work/shop-api'
THOUGHT = ('先确认 Config::load 的调用方，再决定把默认值放在哪一层。'
           '现在 main.rs 和 tests/config.rs 都直接调 load()，改签名会动到这两处；'
           '环境变量是在 env.rs 里最后读的，所以它天然在最上面。') * 9


def iso(sec):
    t = dt.datetime(2026, 12, 12, 18, 0, tzinfo=TZ) + dt.timedelta(seconds=sec)
    return t.astimezone(dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%S.%f')[:-3] + 'Z'


def main(home):
    lines, n, msg = [], [0], [0]

    def base(kind, sec):
        n[0] += 1
        return {'type': kind, 'uuid': f'n6f{n[0]:05d}', 'sessionId': SID, 'cwd': CWD, 'gitBranch': 'main',
                'isSidechain': False, 'timestamp': iso(sec)}

    def user(sec, content, **extra):
        r = base('user', sec)
        r['message'] = {'role': 'user', 'content': content}
        r.update(extra)
        lines.append(r)

    def agent(sec, content):
        msg[0] += 1
        r = base('assistant', sec)
        r['message'] = {'id': f'msg_6f{msg[0]:05d}', 'role': 'assistant', 'model': 'claude-synthetic-1',
                        'content': content, 'usage': {'input_tokens': 900, 'output_tokens': 300,
                                                      'cache_read_input_tokens': 18000,
                                                      'cache_creation_input_tokens': 0}}
        lines.append(r)

    def call(sec, name, inp, out, err=False, took=2):
        cid = f'toolu_6f{msg[0] + 1:05d}'
        agent(sec, [{'type': 'tool_use', 'id': cid, 'name': name, 'input': inp}])
        user(sec + took, [{'type': 'tool_result', 'tool_use_id': cid, 'is_error': err, 'content': out}])

    lines.append({'type': 'ai-title', 'aiTitle': '把配置加载改成分层的', 'sessionId': SID})
    user(0, '把配置加载改成分层的：默认值 < 配置文件 < 环境变量')
    agent(4, [{'type': 'thinking', 'thinking': THOUGHT, 'signature': 'c2ln'}])
    for i, f in enumerate(['src/config/mod.rs', 'src/config/layers.rs', 'src/config/env.rs',
                           'src/config/file.rs', 'src/config/defaults.rs', 'tests/config.rs']):
        call(20 + i * 6, 'Read', {'file_path': f'{CWD}/{f}'}, f'(内容 {30 + i * 9} 行)')
    agent(60, [{'type': 'text', 'text': '默认值放在最下面一层，先加 layers.rs。'}])
    call(66, 'Edit', {'file_path': f'{CWD}/src/config/layers.rs', 'old_string': 'old', 'new_string': 'new'},
         f'The file {CWD}/src/config/layers.rs has been updated.')
    call(80, 'Bash', {'command': 'cargo test -p config', 'description': 'Run tests'}, 'Compiling config v0.1.0 …', took=40)
    user(122, [{'type': 'text', 'text': '[Request interrupted by user for tool use]'}])
    user(1200, '<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args></command-args>')
    lines.append({**base('system', 1210), 'subtype': 'compact_boundary', 'content': 'Conversation compacted',
                  'compactMetadata': {'trigger': 'manual', 'preTokens': 182000}})
    user(1211, 'This session is being continued from a previous conversation. (synthetic summary)', isCompactSummary=True)
    lines.append('{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"cut off')
    agent(1220, [{'type': 'text', 'text': '接着改：环境变量放在最上面一层。'}])
    call(1230, 'Edit', {'file_path': f'{CWD}/src/config/env.rs', 'old_string': 'old', 'new_string': 'new'},
         f'The file {CWD}/src/config/env.rs has been updated.')
    call(1300, 'Bash', {'command': 'cargo test -p config', 'description': 'Run tests'}, 'test result: ok. 12 passed', took=60)
    agent(1440, [{'type': 'text', 'text': '改好了：默认值、配置文件、环境变量三层，测试全过。'}])
    user(3540, '不对，环境变量前缀是 SHOP_，不是 APP_')
    call(3550, 'Edit', {'file_path': f'{CWD}/src/config/env.rs', 'old_string': 'APP_', 'new_string': 'SHOP_'},
         f'The file {CWD}/src/config/env.rs has been updated.')
    agent(3570, [{'type': 'text', 'text': '前缀改成 SHOP_ 了。'}])
    d = os.path.join(home, '.claude/projects', '-work-shop-api')
    os.makedirs(d, exist_ok=True)
    p = os.path.join(d, SID + '.jsonl')
    with open(p, 'w', encoding='utf-8') as f:
        for r in lines:
            f.write((r if isinstance(r, str) else json.dumps(r, ensure_ascii=False)) + '\n')
    print(p)


if __name__ == '__main__':
    main(sys.argv[1])
