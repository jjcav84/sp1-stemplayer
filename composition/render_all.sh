#!/bin/zsh
cd ~/sp1-hacking
rm -f /tmp/sp1stem?_?.wav
for i in 0 1 2 3 4 5 6 7; do
  pkill -f sclang 2>/dev/null; sleep 1
  /Applications/SuperCollider.app/Contents/MacOS/sclang render_sec$i.scd > /tmp/render_sec$i.log 2>&1
  echo "section $i exit: $?"
done
echo ALL-SECTIONS-COMPLETE
