"""Motion demo for the session strip: python3 motion.py OUTDIR -> OUTDIR/motion.html

Open it in a browser (it loops), or pass #t=SECONDS to freeze one moment (used to make the GIF).
What moves, and when (nothing moves on its own except a live session's end and a replay):
  0.0-0.8  opening: the strip draws left to right in session order
  0.8-2.2  each check that did not pass pulses twice, then stays still
  2.6-3.0  reading moves to turn 4: turn 2 fades back, turn 4 comes up
  3.4-4.4  hover on a red end: the round lifts, a card says what it was
  4.8-8.8  replay (space): a playhead sweeps, what has not happened yet is faint
  always   a session still being written: its end breathes and grows
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import reader
import strip as S
from data import BG_TASKS, TURNS

W = 1920


def build():
    C = dict(reader.LIGHT)
    html_, h = S.strip(W, C, 'light', turns=TURNS, focus_turn=2, bg_tasks=BG_TASKS)
    P = S.CHART['light']
    T0, T1 = TURNS[0]['start'], TURNS[-1]['end']
    return f'''<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><style>{reader.css()}
.demo-head{{height:44px;display:flex;align-items:center;gap:20px;padding:0 24px;background:#ECE8E1;font-size:13px;color:#57534C}}
.demo-head b{{color:#1D1C1A}}
.stage{{position:relative;background:{C["bg"]}}}
.round{{transition:opacity .25s ease, transform .15s ease}}
.ring{{position:absolute;width:14px;height:14px;border-radius:50%;border:2px solid {P["bad"]};pointer-events:none;opacity:0}}
.card{{position:absolute;background:#fff;border:1px solid {C["line"]};border-radius:10px;padding:10px 14px;font-size:14px;
 box-shadow:0 6px 24px rgba(29,28,26,.12);white-space:nowrap;opacity:0;pointer-events:none}}
.playhead{{position:absolute;top:18px;width:2px;height:62px;background:{C["ink"]};opacity:0}}
.playhead span{{position:absolute;top:64px;left:-22px;width:46px;text-align:center;font-size:12px;background:{C["ink"]};color:{C["bg"]};border-radius:4px}}
.live{{position:absolute;width:10px;height:10px;border-radius:50%;background:{P["model"]}}}
.livelab{{position:absolute;font-size:12px;color:{C["faint"]}}}
</style></head><body style="width:{W}px;margin:0;overflow:hidden">
<div class="demo-head"><b>会话条动效演示</b><span id="phase">打开</span><span style="flex:1"></span>
<span>这一栏是演示说明，不在界面里 · 地址后加 #t=秒 可以停在某一刻</span></div>
<div class="stage" id="stage">{html_}
<div class="playhead" id="ph"><span id="phl"></span></div>
<div class="card" id="card"><div style="color:{C["faint"]};font-size:12px">第 2 回合 · 第 2 轮 · 18:08:50</div>
<div><span class="mono" style="font-size:13.5px">cargo test -p config</span> <span style="color:{C["bad"]}">✗ 1 项失败</span></div>
<div style="color:{C["faint"]};font-size:12px">14 秒 · 点一下跳到这一步</div></div>
<div class="live" id="live"></div><div class="livelab" id="livelab">正在写入</div>
</div>
<script>
const T0={T0}, T1={T1}, W={W};
const stage=document.getElementById('stage');
const rounds=[...stage.querySelectorAll('.round')];
const fails=[...stage.querySelectorAll('.fail')];
const bgs=[...stage.querySelectorAll('.bg')];
const sr=stage.getBoundingClientRect();
const geo=rounds.map(r=>{{const b=r.getBoundingClientRect();return {{x:b.left-sr.left,w:b.width,y:b.top-sr.top,h:b.height,
  a:+r.firstElementChild.dataset.a,b:+r.lastElementChild.dataset.b,turn:0}}}});
// which turn each round belongs to: by the turn boundaries in session seconds
const turns={[[t['start'] - T0, t['end'] - T0] for t in TURNS]};
geo.forEach(g=>{{g.turn=turns.findIndex(([s,e])=>g.a>=s-1&&g.b<=e+1)+1}});
const rings=fails.map(f=>{{const b=f.getBoundingClientRect();const r=document.createElement('div');r.className='ring';
  r.style.left=(b.left-sr.left)+'px';r.style.top=(b.top-sr.top)+'px';stage.appendChild(r);return r}});
const last=geo[geo.length-1];
const live=document.getElementById('live'), livelab=document.getElementById('livelab');
const card=document.getElementById('card'), ph=document.getElementById('ph'), phl=document.getElementById('phl');
const phase=document.getElementById('phase');
const ease=x=>1-Math.pow(1-Math.min(Math.max(x,0),1),3);
const sessionX=s=>{{ // session seconds -> x, through the rounds
  for(const g of geo){{ if(s<=g.b) return s<g.a? g.x : g.x+g.w*(s-g.a)/(g.b-g.a); }} return last.x+last.w; }};
function frame(t){{
  const L=t%10.0;
  // 1. opening wipe
  const wipe=ease(L/0.8)*W;
  // 3. focus: turn 2 until 2.6s, then turn 4
  const f4=ease((L-2.6)/0.35);
  // 5. replay
  const rp=(L>=4.8&&L<8.8)?(L-4.8)/4.0:null;
  const playS=rp===null?null:rp*(T1-T0);
  geo.forEach((g,i)=>{{
    const r=rounds[i];
    const vis=Math.max(0,Math.min(g.w,wipe-g.x));
    r.style.clipPath=`inset(0 ${{g.w-vis}}px 0 0)`;
    let op = g.turn===2 ? 1-0.68*f4 : g.turn===4 ? 0.32+0.68*f4 : 0.32;
    if(playS!==null) op = g.a<=playS ? 1 : 0.18;
    r.style.opacity=op;
    r.style.transform='';
  }});
  // the turn labels follow the reading position
  const cur = playS!==null ? geo.filter(g=>g.a<=playS).map(g=>g.turn).pop()||1 : (f4>0.5?4:2);
  stage.querySelectorAll('.lab').forEach(l=>{{ const on=+l.dataset.n===cur; l.style.color=on?'{reader.LIGHT["ink"]}':'{reader.LIGHT["muted"]}';
    l.style.fontWeight=on?600:400; const b=l.querySelector('.badge'); b.style.background=on?'{reader.LIGHT["ink"]}':'{reader.LIGHT["line"]}';
    b.style.color=on?'{reader.LIGHT["bg"]}':'{reader.LIGHT["ink"]}'; }});
  // 4. hover on the first red end of turn 2
  const hi=geo.findIndex(g=>g.turn===2&&rounds[geo.indexOf(g)].lastElementChild.dataset.kind==='bad');
  const hv=(L>=3.4&&L<4.4);
  if(hi>=0){{ rounds[hi].style.transform=hv?'translateY(-3px) scaleY(1.35)':''; if(hv) rounds[hi].style.opacity=1; }}
  card.style.opacity=hv?1:0;
  if(hi>=0){{ card.style.left=(geo[hi].x+geo[hi].w-40)+'px'; card.style.top=(geo[hi].y+28)+'px'; }}
  // 2. pulses: twice, after the wipe has passed
  rings.forEach((rg,i)=>{{
    const fx=parseFloat(rg.style.left); const start=0.8+fx/W*0.3;
    const k=(L-start)/0.6;
    if(k>0&&k<2){{ const q=k%1; rg.style.opacity=(1-q)*0.9; rg.style.transform=`scale(${{1+q*1.6}})`; }}
    else {{ rg.style.opacity=0; }}
  }});
  fails.forEach(f=>{{ const fx=f.getBoundingClientRect().left-sr.left; f.style.opacity=wipe>fx?1:0; }});
  bgs.forEach(b=>{{ const bx=parseFloat(b.style.left); b.style.opacity=wipe>bx?(playS===null?1:0.5):0; }});
  // replay head
  if(playS!==null){{ const x=sessionX(playS); ph.style.opacity=1; ph.style.left=x+'px';
    const c=(T0+playS)|0; phl.textContent=String((c/3600)|0).padStart(2,'0')+':'+String(((c%3600)/60)|0).padStart(2,'0'); }}
  else ph.style.opacity=0;
  // live end: breathes, always
  const br=(Math.sin(t*Math.PI*2/1.6)+1)/2;
  live.style.left=(last.x+last.w+6)+'px'; live.style.top=(last.y+2)+'px';
  live.style.opacity=(wipe>=W-30?1:0)*(0.35+0.65*br); live.style.transform=`scale(${{0.8+0.4*br}})`;
  livelab.style.left=(last.x+last.w-30)+'px'; livelab.style.top=(last.y+20)+'px'; livelab.style.opacity=0;
  phase.textContent = L<0.8?'打开：按时间顺序画出来' : L<2.4?'没通过的检查闪两下，然后不动' : L<3.3?'读到第 4 回合：第 2 回合退下去，第 4 回合亮起来'
    : L<4.6?'悬停：这一轮抬起来，卡片说明是什么' : L<8.8?'回放（空格）：播放头扫过，还没发生的部分是淡的' : '会话还在写：末端在呼吸';
}}
const m=location.hash.match(/t=([0-9.]+)/);
if(m){{ const st=document.createElement('style'); st.textContent='.round{{transition:none!important}}'; document.head.appendChild(st); frame(parseFloat(m[1])); }}
else {{ const s=performance.now(); const loop=n=>{{frame((n-s)/1000); requestAnimationFrame(loop)}}; requestAnimationFrame(loop); }}
</script></body></html>'''


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    with open(os.path.join(out, 'motion.html'), 'w', encoding='utf-8') as f:
        f.write(build())
    print('ok')
