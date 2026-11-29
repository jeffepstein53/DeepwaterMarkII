#!/bin/zsh
# Screenshot of the real Tauri app's window (macOS: WKWebView, the app's own tauri:// origin, its native players), in an
# isolated test profile (never the user's preferences or data). The Qt app's tools/shot.sh for the packaged app;
# tools/shot.mjs is the quicker one (WebKit against the dev bridge, any size, no build of the app needed).
#   tauri/tools/app-shot.sh <page id> <out.png> [delay ms=8000] [size=1600x1042] [app binary]
# Default binary: src-tauri/target/{release,debug}/bundle/macos/Deepwater.app (npx tauri build [--debug] --bundles app).
# Extra env passes through (DW_* hooks); DW_LANG=fr renders in French, DW_THEME=<id> in that theme. The window must fit
# the screen (bigger sizes: tools/shot.mjs). The capture includes the window's title bar. Needs the screen recording
# permission for the terminal (System Settings › Privacy & Security). The app is ended after the shot in any case.
set -e
HERE=${0:A:h}; TAURI=${HERE:h}
PAGE=$1; OUT=$2; DELAY=${3:-8000}; SIZE=${4:-1600x1042}; BIN=$5
[[ -n $PAGE && -n $OUT ]] || { echo "usage: tauri/tools/app-shot.sh <page> <out.png> [delay] [WxH] [binary]"; exit 2 }
[[ $OSTYPE == darwin* ]] || { echo "app-shot.sh: macOS only (elsewhere: node tools/shot.mjs)"; exit 2 }
if [[ -z $BIN ]]; then
  for b in release debug; do
    f=$TAURI/src-tauri/target/$b/bundle/macos/Deepwater.app/Contents/MacOS/deepwater
    [[ -x $f ]] && { BIN=$f; break }
  done
fi
[[ -n $BIN && -x $BIN ]] || { echo "no Tauri app bundle: cd tauri && npx tauri build --debug --bundles app"; exit 1 }
: ${DW_PROFILE:=${TMPDIR:-/tmp}/deepwater-tauri-test-profile}
: ${DW_CACHE_DIR:=${TMPDIR:-/tmp}/deepwater-test-cache}
export DW_PROFILE DW_CACHE_DIR
ARGS=(--page $PAGE --size $SIZE)
[[ -n $DW_LANG ]] && ARGS+=(--lang $DW_LANG)
[[ -n $DW_THEME ]] && ARGS+=(--theme $DW_THEME)
$BIN $ARGS >>${DW_APP_LOG:-/dev/null} 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null; wait $PID 2>/dev/null' EXIT
# the app's window number (its process, layer 0), for screencapture -l
winid() {
  osascript -l JavaScript -e "ObjC.import('CoreGraphics'); var a = ObjC.deepUnwrap(ObjC.castRefToObject(\$.CGWindowListCopyWindowInfo(1, 0))) || [];
    a.filter(function(w){ return w.kCGWindowOwnerPID == $PID && w.kCGWindowLayer == 0; }).map(function(w){ return w.kCGWindowNumber; })[0] || ''"
}
ID=''
for i in {1..150}; do
  kill -0 $PID 2>/dev/null || { echo "the app ended before its window showed"; exit 1 }
  ID=$(winid); [[ -n $ID ]] && break
  sleep 0.2
done
[[ -n $ID ]] || { echo "no window of the app after 30 s"; exit 1 }
sleep $(( DELAY / 1000.0 ))
mkdir -p ${OUT:h}
screencapture -o -x -l$ID $OUT
echo "$OUT (window $ID, $SIZE)"
