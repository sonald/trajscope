#!/bin/bash
# render.sh DIR NAME W H : headless Chrome screenshot of DIR/NAME.html -> DIR/NAME.png (local fonts only)
d=$1; n=$2; w=$3; h=$4
google-chrome --headless=new --disable-gpu --no-sandbox --hide-scrollbars --force-device-scale-factor=${SCALE:-1} \
  --window-size=$w,$h --screenshot="$d/$n.png" "file://$d/$n.html" >/dev/null 2>&1
echo "$d/$n.png"
