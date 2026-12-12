"""Settings: the 模型 section (LLM via API, user's own key) plus the 发送 section below it. Synthetic values.
Everything in a trajectory may be sent (decided 2026-12-12), so there is no field filter, cap or never-send list here."""
from look import *

SECTIONS = ['来源', '模型', '发送', '快捷键']


def subnav(active):
    items = ''.join(
        f'<a href="#" style="display: flex; align-items: center; height: 44px; padding: 0 14px; border-radius: 8px; '
        f'background: {C.sel if s == active else "transparent"}; color: {C.ink if s == active else C.muted}; '
        f'font-weight: {500 if s == active else 400}; text-decoration: none">{s}</a>'
        for s in SECTIONS)
    return (f'<nav aria-label="设置分区" style="flex: none; width: 200px; display: flex; flex-direction: column; gap: 2px; padding-top: 4px">'
            f'{items}</nav>')


def field(fid, name, control, hint=''):
    h = f'<span id="{fid}-hint" style="font-size: 13.5px; color: {C.faint}">{hint}</span>' if hint else ''
    return (f'<div style="display: flex; flex-direction: column; gap: 8px">'
            f'<label for="{fid}" style="font-size: 14px; font-weight: 500">{name}</label>{control}{h}</div>')


def text_input(fid, value, kind='text', described=False):
    d = f' aria-describedby="{fid}-hint"' if described else ''
    font = f'font-family: {MONO}; font-size: 14px' if kind == 'password' else 'font-size: 15px'
    return (f'<input id="{fid}" type="{kind}" value="{value}"{d} style="height: 44px; box-sizing: border-box; padding: 0 14px; '
            f'border: 1px solid {C.line2}; border-radius: 8px; background: {C.card}; color: {C.ink}; {font}; width: 100%">')


def radio(name, rid, text, checked=False):
    on = checked
    return (f'<label for="{rid}" style="flex: 1; display: flex; align-items: center; gap: 10px; height: 44px; padding: 0 14px; '
            f'border: 1px solid {C.ink if on else C.line2}; border-radius: 8px; background: {C.card}; cursor: pointer">'
            f'<input type="radio" id="{rid}" name="{name}"{" checked" if on else ""} style="margin: 0; accent-color: {C.ink}">{text}</label>')


service = (f'<fieldset style="border: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px">'
           f'<legend style="padding: 0; margin-bottom: 8px; font-size: 14px; font-weight: 500">服务</legend>'
           f'<div style="display: flex; gap: 12px">{radio("svc", "svc-anthropic", "Anthropic", True)}{radio("svc", "svc-openai", "OpenAI 兼容")}</div>'
           f'</fieldset>')

key_row = (f'<div style="display: flex; gap: 12px">{text_input("api-key", "sk-ant-••••••••••••••••3f9a", "password", True)}'
           f'{button("更换")}</div>')

model_select = (f'<select id="model" style="height: 44px; box-sizing: border-box; padding: 0 12px; border: 1px solid {C.line2}; '
                f'border-radius: 8px; background: {C.card}; color: {C.ink}; font-size: 15px; width: 100%">'
                f'<option selected>claude-sonnet-5.5</option><option>claude-opus-5.5</option><option>claude-haiku-5.5</option></select>')

test_row = (f'<div style="display: flex; align-items: center; gap: 14px">{button("测试连接")}'
            f'<span role="status" style="display: inline-flex; align-items: center; gap: 6px; color: {C.muted}">{icon("check", 16, C.muted)}连接正常</span></div>')

model_section = f'''<section aria-labelledby="sec-model" style="display: flex; flex-direction: column; gap: 22px">
<div style="display: flex; flex-direction: column; gap: 4px">
<h2 id="sec-model" style="margin: 0; font-size: 18px; font-weight: 600">模型</h2>
<p style="margin: 0; color: {C.muted}">用你自己的 API key。没打开 LLM 功能时，什么都不会发出去。</p>
</div>
{service}
{field("api-base", "地址", text_input("api-base", "https://api.anthropic.com", "url"))}
{field("api-key", "API key", key_row, "存在系统钥匙串里")}
{field("model", "默认模型", model_select)}
{test_row}
</section>'''


def switch_row(sid, title, checked=True):
    return (f'<label for="{sid}" style="display: flex; align-items: center; gap: 14px; min-height: 52px; border-bottom: 1px solid {C.line}; cursor: pointer">'
            f'<span style="flex: 1">{title}</span>'
            f'<input type="checkbox" role="switch" id="{sid}"{" checked" if checked else ""} style="width: 20px; height: 20px; margin: 0; accent-color: {C.ink}"></label>')


egress_section = f'''<section aria-labelledby="sec-egress" style="display: flex; flex-direction: column; gap: 12px; border-top: 1px solid {C.line}; padding-top: 32px">
<h2 id="sec-egress" style="margin: 0 0 4px; font-size: 18px; font-weight: 600">发送</h2>
<div style="display: flex; flex-direction: column">
{switch_row("ask-first", "第一次在一个项目里用时，先给我看发什么、多少钱")}
</div>
</section>'''

form = (f'<form style="flex: 1; min-width: 0; max-width: 560px; display: flex; flex-direction: column; gap: 40px">'
        f'{model_section}{egress_section}</form>')

inner = (f'<div style="flex: 1; min-height: 0; overflow: hidden; padding: 40px 56px; box-sizing: border-box; display: flex; flex-direction: column; gap: 32px">'
         f'{page_title("设置")}'
         f'<div style="display: flex; gap: 56px; min-height: 0">{subnav("模型")}{form}</div></div>')

write('Settings.dc.html', page('设置 · 模型', app_shell('设置', inner)))
