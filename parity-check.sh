#!/bin/bash
# end-to-end bit parity: run extracted sp1post on golden inputs, compare bytes
set -e
echo "staging inputs..."
rm -f /tmp/sp1stem?_?.wav /tmp/sp1stem?.wav /tmp/sp1final_stem?.wav /tmp/sp1mix.wav
cp ~/sp1-golden/sp1stem?_?.wav /tmp/ 2>/dev/null || cp /tmp/sp1golden-in/sp1stem?_?.wav /tmp/
echo "running extracted sp1post..."
~/sp1-stemplayer/target/release/sp1post 206 2>&1 | grep -a "mixdown\|tail frames" | tail -2
echo "comparing..."
FAIL=0
for f in sp1final_stem1.wav sp1final_stem2.wav sp1final_stem3.wav sp1final_stem4.wav sp1mix.wav; do
  A=$(md5sum /tmp/$f | awk '{print $1}')
  B=$(md5sum ~/sp1-golden/$f 2>/dev/null | awk '{print $1}')
  if [ "$A" = "$B" ]; then echo "  $f BIT-EXACT"; else echo "  $f DIFFERS new=$A golden=$B"; FAIL=1; fi
done
[ $FAIL -eq 0 ] && echo "PARITY-PROVEN" || echo "PARITY-FAILURE"
