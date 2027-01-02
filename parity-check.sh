#!/bin/bash
# end-to-end bit parity: run extracted sp1post on golden inputs, compare bytes
set -e
echo "staging inputs..."
rm -f /tmp/sp1stem?_?.wav /tmp/sp1stem?.wav /tmp/sp1final_stem?.wav /tmp/sp1mix.wav
cp ~/sp1-golden/sp1stem?_?.wav /tmp/ 2>/dev/null || cp /tmp/sp1golden-in/sp1stem?_?.wav /tmp/
echo "running extracted sp1post..."
# the instrument interface: the config names stems/roles/sections — the old
# positional argv died with the hardcoded chain. cavazos112.toml IS the
# chunked-path regression config.
cp ~/sp1-stemplayer/configs/cavazos112.toml /tmp/ 2>/dev/null || cp /home/orkidlabs/sp1-stemplayer/configs/cavazos112.toml /tmp/
~/sp1-stemplayer/target/release/sp1post /tmp/cavazos112.toml 2>&1 | grep -a "mixdown\|tail frames" | tail -2
echo "comparing..."
# oracle selection: ~/sp1-golden holds ARM (MacBook) bytes, which differ from
# x86 output at the libm ulp level BY DESIGN (rms ~1.5e-6, peak 1 s16 LSB).
# same-platform bit-exactness is the meaningful regression test, so prefer the
# x86 reference set; fall back to ARM only with the caveat printed.
if [ -d ~/sp1-golden-x86 ]; then
  GOLDEN=~/sp1-golden-x86
elif [ -d ~/sp1-golden ]; then
  GOLDEN=~/sp1-golden
  echo "WARNING: comparing against ARM golden — expect ulp-level DIFFERS on x86; check RMS instead"
else
  echo "no golden reference set found"; exit 1
fi
FAIL=0
# stems print by NAME now — drums/bass/pads/stabs map to positional golden 1-4
for f in sp1final_stemdrums.wav sp1final_stembass.wav sp1final_stempads.wav sp1final_stemstabs.wav sp1mix.wav; do
  case $f in
    sp1final_stemdrums.wav) G=sp1final_stem1.wav;;
    sp1final_stembass.wav)  G=sp1final_stem2.wav;;
    sp1final_stempads.wav)  G=sp1final_stem3.wav;;
    sp1final_stemstabs.wav) G=sp1final_stem4.wav;;
    *) G=$f;;
  esac
  A=$(md5sum /tmp/$f | awk '{print $1}')
  B=$(md5sum $GOLDEN/$G 2>/dev/null | awk '{print $1}')
  if [ "$A" = "$B" ]; then echo "  $f BIT-EXACT"; else echo "  $f DIFFERS (golden $G) new=$A golden=$B"; FAIL=1; fi
done
[ $FAIL -eq 0 ] && echo "PARITY-PROVEN" || echo "PARITY-FAILURE"
