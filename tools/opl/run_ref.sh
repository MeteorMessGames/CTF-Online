#!/bin/bash
# Records DOSBox-X's OPL (Nuked core) playing oplt.com into a WAV through DOSBox-X's own audio capture. Nothing is audible:
# SDL uses the dummy audio driver. The capture hotkey does not work under Xvfb, so the Capture menu is clicked instead
# (coordinates are for the default 1024x768 menu bar).
# usage: run_ref.sh DIR_WITH_OPLT_COM OUT.wav [seconds_to_record]
set -e
D=$1; OUT=$2; SECS=${3:-80}
export DISPLAY=:96
pgrep -f "Xvfb :96" >/dev/null || { Xvfb :96 -screen 0 1024x768x24 >/dev/null 2>&1 & sleep 1; }
CAP=$HOME/.var/app/com.dosbox_x.DOSBox-X/capture_opl; mkdir -p $CAP; rm -f $CAP/*.wav
flatpak run --filesystem=$D --filesystem=$CAP --env=SDL_AUDIODRIVER=dummy com.dosbox_x.DOSBox-X -fastlaunch \
  -set "sblaster sbtype=sb2" -set "sblaster oplmode=opl2" -set "sblaster oplemu=nuked" -set "sblaster oplrate=49716" -set "mixer rate=49716" \
  -set "dosbox captures=$CAP" -c "mount c $D" -c "c:" >/dev/null 2>&1 &
sleep 10
PID=$(pgrep -n -f '^/app/bin/dosbox-x')
xdotool mousemove 523 191 click 1; sleep 1; xdotool mousemove 572 281 click 1; sleep 1.5   # Capture > Record audio to WAV
xdotool mousemove 300 450; xdotool type --delay 100 "oplt"; xdotool key Return
sleep $SECS
xdotool mousemove 523 191 click 1; sleep 1; xdotool mousemove 572 281 click 1; sleep 2     # stop
kill -9 $PID 2>/dev/null || true
cp $CAP/*.wav $OUT; rm -f $CAP/*.wav
