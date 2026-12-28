#!/usr/bin/env bash
# Drive the Mnemosyne window on Hyprland for UI tests. Coordinates are relative to the window.
# Needs: ydotool (with ydotoold running), wtype, grim, hyprctl. Hyprland Lua config syntax.
# Start the daemon for one session:
#   sudo ydotoold --socket-path=/run/user/$(id -u)/.ydotool_socket --socket-own=$(id -u):$(id -g)
#   drive.sh shot NAME | click X Y | dclick X Y | rclick X Y | sclick X Y (shift)
#   drive.sh drag X1 Y1 X2 Y2 | type TEXT | key KEYNAME | ctrl KEY | focus
set -e
export YDOTOOL_SOCKET=/run/user/$(id -u)/.ydotool_socket
S=${SHOTS:-/tmp/mnemosyne-shots}; mkdir -p "$S"
geo() { hyprctl clients -j | python3 -c "import json,sys; c=[c for c in json.load(sys.stdin) if c['class']=='mnemosyne'][0]; print(c['at'][0],c['at'][1],c['size'][0],c['size'][1])"; }
read WX WY WW WH < <(geo)
mv() { hyprctl dispatch "hl.dsp.cursor.move({x=$((WX+$1)),y=$((WY+$2))})" >/dev/null; sleep 0.08; }
focus() { :; }
case "$1" in
  focus) focus ;;
  shot) sleep 0.4; grim -g "$WX,$WY ${WW}x${WH}" "$S/$2.png"; echo "$S/$2.png" ;;
  click) focus; mv $2 $3; ydotool click 0xC0 >/dev/null ;;
  dclick) focus; mv $2 $3; ydotool click --repeat 2 --next-delay 60 0xC0 >/dev/null ;;
  rclick) focus; mv $2 $3; ydotool click 0xC1 >/dev/null ;;
  sclick) focus; mv $2 $3; ydotool key 42:1 >/dev/null; ydotool click 0xC0 >/dev/null; ydotool key 42:0 >/dev/null ;;
  drag) focus; mv $2 $3; ydotool click 0x40 >/dev/null; sleep 0.1
        for i in 1 2 3 4 5 6 7 8 9 10; do mv $(( $2 + ($4-$2)*i/10 )) $(( $3 + ($5-$3)*i/10 )); done
        sleep 0.1; ydotool click 0x80 >/dev/null ;;
  type) focus; wtype -- "$2" ;;
  key) focus; wtype -k "$2" ;;
  ctrl) focus; wtype -M ctrl -k "$2" -m ctrl ;;
esac
