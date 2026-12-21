"""One hand-shaped, synthetic Claude Code session for the v4 reader mocks.

Shape follows what the core already derives from records (turns, rounds, segments, steps,
highlight kinds 测试失败/你纠正, durations split into 模型/工具/你离开, files +/-). Nothing here is
from a real session.
"""

T0 = 18 * 3600 + 2 * 60 + 10  # 18:02:10


def hm(t):
    return f'{t // 3600:02d}:{t % 3600 // 60:02d}'


def dur(s):
    if s < 60:
        return f'{s} 秒'
    if s < 3600:
        m, r = divmod(s, 60)
        return f'{m} 分 {r} 秒' if r and m < 10 else f'{m} 分钟'
    h, m = divmod(s // 60, 60)
    return f'{h} 小时 {m} 分'


def at(h, m, s=0):
    return h * 3600 + m * 60 + s


# A round: (start, end, summary, verify result or None, steps, kind of failure text)
# A step: (n, kind, title, detail, start, end, status)  status: ok | fail | sub
SESSION = dict(
    project='shop-api', harness='Claude Code', model='claude-sonnet (合成)', branch='main',
    title='把配置加载改成分层的', start=at(18, 2, 10), end=at(19, 1, 40), cost=1.84,
    tokens='1.2 M', files=[('src/config/layers.rs', 118, 0), ('src/config/mod.rs', 41, 63),
                           ('tests/config.rs', 36, 4), ('src/main.rs', 6, 9), ('src/env.rs', 12, 7),
                           ('README.md', 14, 3)],
    time_split=[('模型', 11 * 60 + 40), ('跑命令', 6 * 60 + 50), ('读写文件', 2 * 60 + 10), ('子代理', 2 * 60 + 20),
                ('你离开', 35 * 60 + 30)],
)

TURNS = [
    dict(n=1, start=at(18, 2, 10), end=at(18, 4, 30), steps=6,
         prompt='看一下 config 模块现在是怎么加载配置的', outcome='只看没改', fails=0,
         rounds=[(at(18, 2, 10), at(18, 4, 30), '查看 5 个文件，搜索 2 次', None, 6)]),
    dict(n=2, start=at(18, 5, 0), end=at(18, 19, 40), steps=41,
         prompt='把配置加载改成分层的：默认值 < 配置文件 < 环境变量。测试要全过。',
         outcome='测试失败 3 次，最后通过', fails=3,
         rounds=[
             (at(18, 5, 0), at(18, 6, 40), '查看 4 个文件，搜索 1 次', None, 6),
             (at(18, 6, 40), at(18, 9, 10), '新建 layers.rs，改 mod.rs → cargo test', '✗ 1 项失败', 7),
             (at(18, 9, 10), at(18, 11, 30), '子代理找出读环境变量的 6 处 → 改 2 个文件', None, 5),
             (at(18, 11, 30), at(18, 12, 50), '改 layers.rs → cargo test', '✗ 2 项失败', 4),
             (at(18, 12, 50), at(18, 15, 20), '改 tests/config.rs → cargo test', '✗ 编译不过', 6),
             (at(18, 15, 20), at(18, 16, 30), '改 layers.rs → cargo test', '通过', 3),
             (at(18, 16, 30), at(18, 18, 50), '改 2 个文件 → cargo clippy', '通过', 6),
             (at(18, 18, 50), at(18, 19, 40), 'cargo test --all', '通过 52 项', 4),
         ]),
    dict(n=3, start=at(18, 55, 10), end=at(18, 57, 20), steps=5,
         prompt='不对，环境变量前缀是 SHOP_，不是 APP_', outcome='你纠正 · 改 2 个文件，测试通过', fails=0,
         corrected=True,
         rounds=[(at(18, 55, 10), at(18, 57, 20), '改 env.rs、layers.rs → cargo test', '通过', 5)]),
    dict(n=4, start=at(18, 57, 40), end=at(19, 1, 40), steps=4,
         prompt='README 里的配置说明也更新一下', outcome='改了 README', fails=0,
         rounds=[(at(18, 57, 40), at(19, 1, 40), '查看 README，改 1 处', None, 4)]),
]

# Turn 2, round 2 opened: its steps (numbers count tool calls within the turn).
ROUND2_STEPS = [
    (7, '读', 'src/config/mod.rs', '', at(18, 6, 40), at(18, 6, 44), 'ok'),
    (8, '新建', 'src/config/layers.rs', '+118', at(18, 7, 20), at(18, 7, 26), 'ok'),
    (9, '改', 'src/config/mod.rs', '+22 −41', at(18, 7, 58), at(18, 8, 3), 'ok'),
    (10, '改', 'src/main.rs', '+3 −5', at(18, 8, 20), at(18, 8, 24), 'ok'),
    (11, '跑', 'cargo build', '', at(18, 8, 30), at(18, 8, 46), 'ok'),
    (12, '测试', 'cargo test -p config', '✗ 1 项失败', at(18, 8, 50), at(18, 9, 4), 'fail'),
    (13, '读', 'tests/config.rs', '', at(18, 9, 5), at(18, 9, 10), 'ok'),
]

MODEL_TEXT = {
    (2, 1): '现在是一次性读 config.toml 再整体覆盖。我先把三层拆开：默认值、文件、环境变量。',
    (2, 2): '有一项失败：file_overrides_default 期望 port=8080，拿到 3000。文件层没合进来。',
}

HIGHLIGHTS = [
    ('测试失败', 'cargo test -p config · ✗ 1 项失败', 2, 12, at(18, 9, 4)),
    ('测试失败', 'cargo test · ✗ 2 项失败', 2, 22, at(18, 12, 40)),
    ('测试失败', 'cargo test · ✗ 编译不过', 2, 28, at(18, 15, 5)),
    ('你纠正', '环境变量前缀是 SHOP_，不是 APP_', 3, None, at(18, 55, 10)),
]

TEST_CMD = 'cargo test -p config'
TEST_OUT = '''   Compiling shop-config v0.4.0 (/work/shop-api/crates/config)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 9.81s
     Running unittests src/lib.rs (target/debug/deps/shop_config-3f9c)

running 14 tests
test layers::tests::defaults_only ... ok
test layers::tests::env_overrides_file ... ok
test layers::tests::empty_env_is_ignored ... ok
test layers::tests::file_overrides_default ... FAILED
test layers::tests::unknown_key_is_error ... ok

failures:

---- layers::tests::file_overrides_default stdout ----
thread 'layers::tests::file_overrides_default' panicked at src/config/layers.rs:88:9:
assertion `left == right` failed
  left: 3000
 right: 8080

test result: FAILED. 13 passed; 1 failed; 0 ignored; 0 measured; finished in 0.04s'''

DIFF_BEFORE = [  # step 9: the edit just before the failing test
    (' ', 52, 'pub fn load(path: &Path) -> Result<Config> {'),
    ('-', 53, '    let text = fs::read_to_string(path)?;'),
    ('-', 54, '    let mut cfg: Config = toml::from_str(&text)?;'),
    ('+', 53, '    let mut cfg = layers::defaults();'),
    ('+', 54, '    layers::apply_env(&mut cfg, env::vars())?;'),
    (' ', 55, '    cfg.validate()?;'),
    (' ', 56, '    Ok(cfg)'),
]

# Background tasks (run_in_background): the only thing that runs alongside the main line.
BG_TASKS = [(at(18, 10, 0), at(18, 13, 30), 'cargo build --release（后台）')]

# ---- 改动页: src/config/mod.rs, edited four times in this session ----
FILE_EDITS = [  # (turn, step, time, kind, +, -, what came after)
    (2, 9, at(18, 7, 58), '改', 22, 41, ('✗', 'cargo test -p config · 1 项失败')),
    (2, 17, at(18, 10, 40), '改', 9, 6, (None, '没有马上验证')),
    (2, 24, at(18, 13, 20), '改', 6, 12, ('✗', 'cargo test · 编译不过')),
    (3, 3, at(18, 56, 0), '改', 4, 4, ('✓', 'cargo test · 通过')),
]
# net change of the session to mod.rs, side by side: (old_no, old, new_no, new, kind) kind: same/del/add/chg
MOD_NET = [
    (1, 'use std::{env, fs, path::Path};', 1, 'use std::{env, path::Path};', 'chg'),
    (2, '', 2, '', 'same'),
    (3, 'use crate::error::{Error, Result};', 3, 'use crate::error::{Error, Result};', 'same'),
    (None, '', 4, 'mod layers;', 'add'),
    (None, '', 5, 'pub use layers::{Layer, Source};', 'add'),
    (4, '', 6, '', 'same'),
    (5, '#[derive(Debug, Clone, Deserialize)]', 7, '#[derive(Debug, Clone, Default, Deserialize)]', 'chg'),
    (6, 'pub struct Config {', 8, 'pub struct Config {', 'same'),
    (7, '    pub port: u16,', 9, '    pub port: u16,', 'same'),
    (8, '    pub db_url: String,', 10, '    pub db_url: String,', 'same'),
    (9, '    pub log_level: String,', 11, '    pub log_level: String,', 'same'),
    (10, '}', 12, '}', 'same'),
    (11, '', 13, '', 'same'),
    (12, 'pub fn load(path: &Path) -> Result<Config> {', 14, 'pub fn load(path: &Path) -> Result<Config> {', 'same'),
    (13, '    let text = fs::read_to_string(path)?;', 15, '    let mut cfg = layers::defaults();', 'chg'),
    (14, '    let mut cfg: Config = toml::from_str(&text)?;', 16, '    layers::apply_file(&mut cfg, path)?;', 'chg'),
    (15, '    if let Ok(p) = env::var("APP_PORT") {', 17, '    layers::apply_env(&mut cfg, env::vars(), "SHOP_")?;', 'chg'),
    (16, '        cfg.port = p.parse().map_err(Error::Port)?;', None, '', 'del'),
    (17, '    }', None, '', 'del'),
    (18, '    if let Ok(u) = env::var("APP_DB_URL") {', None, '', 'del'),
    (19, '        cfg.db_url = u;', None, '', 'del'),
    (20, '    }', None, '', 'del'),
    (21, '    cfg.validate()?;', 18, '    cfg.validate()?;', 'same'),
    (22, '    Ok(cfg)', 19, '    Ok(cfg)', 'same'),
    (23, '}', 20, '}', 'same'),
]

# ---- 原文页: the records around line 214 ----
RAW_LINES = [  # (line, kind, time, summary, bytes)
    (208, 'model', '18:08:46', '调用 Bash · cargo build', 412),
    (209, 'tool', '18:08:46', '结果 · Finished dev profile in 15.8s', 690),
    (210, 'model', '18:08:49', '思考 · 182 字', 1204),
    (211, 'model', '18:08:50', '调用 Bash · cargo test -p config', 431),
    (212, 'meta', '18:08:50', '进度 · bash_progress', 220),
    (213, 'meta', '18:09:01', '进度 · bash_progress', 221),
    (214, 'fail', '18:09:04', '结果 · 退出码 101 · test result: FAILED', 2310),
    (215, 'model', '18:09:05', '调用 Read · tests/config.rs', 398),
    (216, 'tool', '18:09:05', '结果 · 64 行', 3120),
    (217, 'model', '18:09:09', '文字 · 有一项失败：file_overrides_default…', 980),
    (218, 'model', '18:09:12', '调用 Edit · src/config/layers.rs', 1655),
    (219, 'tool', '18:09:12', '结果 · 已修改', 512),
]
