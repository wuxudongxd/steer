#!/bin/bash
# 用法：shot.sh <board-html> <out.png> '<props-json>' [宽 高]
# 截图专用：把 <ryugi-icon> 预先替换成内联 Lucide SVG（数据来自 Artideck 运行时），注入 window.ryugiProps，
# 经本机临时 HTTP 服务用无头 Chrome 2x 渲染整张画板。不修改画板源文件。
set -euo pipefail
SRC="$1"; OUT="$2"; PROPS="${3:-{\}}"; W="${4:-1280}"; H="${5:-800}"
ICONDIR=$(ls -d ~/.local/share/ryugi/install/versions/*/dist/runtime/icons | tail -1)
DIR=$(cd "$(dirname "$SRC")" && pwd); NAME=".shot-$$.html"; TMP="$DIR/$NAME"
python3 - "$SRC" "$TMP" "$PROPS" "$ICONDIR" <<'PY'
import sys, re, json, os
src,tmp,props,icondir=sys.argv[1:5]
s=open(src).read(); cache={}
def svg(name,size):
    L=name[0]
    if L not in cache:
        f=os.path.join(icondir,L+'.json'); cache[L]=json.load(open(f)) if os.path.exists(f) else {}
    body=cache[L].get(name)
    if body is None: raise SystemExit('unknown icon: '+name)
    return ('<span style="display:inline-flex;vertical-align:middle;flex:none;width:%spx;height:%spx">'
            '<svg xmlns="http://www.w3.org/2000/svg" width="100%%" height="100%%" viewBox="0 0 24 24" fill="none" stroke="currentColor" '
            'stroke-width="2" stroke-linecap="round" stroke-linejoin="round">%s</svg></span>')%(size,size,body)
def rep(m):
    a=m.group(1); n=re.search(r'name="([^"]+)"',a).group(1); z=(re.search(r'size="([^"]+)"',a) or [None,'20'])[1]
    return svg(n,z)
s=re.sub(r'<ryugi-icon([^>]*)></ryugi-icon>',rep,s)
s=s.replace('<head>','<head><script>window.ryugiProps=%s;</script>'%props,1)
open(tmp,'w').write(s)
PY
ROOT=$(cd "$DIR/.." && pwd); REL="$(basename "$DIR")/$NAME"
PORT=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$ROOT" >/dev/null 2>&1 & SRV=$!; disown $SRV 2>/dev/null || true
trap 'kill $SRV 2>/dev/null; rm -f "$TMP"' EXIT
sleep 0.8
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --disable-gpu --hide-scrollbars \
  --force-device-scale-factor=2 --virtual-time-budget=3000 \
  --window-size="$W,$H" --screenshot="$OUT" "http://127.0.0.1:$PORT/$REL" >/dev/null 2>&1
echo "$OUT"
