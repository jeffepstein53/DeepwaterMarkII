#!/bin/zsh
# Screenshot one page in an isolated test profile (never touches the user's preferences or data).
#   tools/shot.sh <page id> <out.png> [delay ms=8000] [size=1600x1042] [build dir=build]
# Extra env passes through (e.g. DW_* page hooks); DW_LANG=fr renders in French, DW_THEME=<id> in that theme. Kills the app after delay + 25 s in any case.
# The app: the Qt build in <build dir> while there is one (Deepwater.app with its Qt frameworks: the reference shots),
# otherwise the Tauri app: its window on macOS (tauri/tools/app-shot.sh, the bundle under tauri/src-tauri/target),
# elsewhere tauri/tools/shot.mjs (WebKit against the dev bridge).
set -e
ROOT=${0:A:h:h}
PAGE=$1; OUT=$2; DELAY=${3:-8000}; SIZE=${4:-1600x1042}; BUILD=${5:-$ROOT/build}
: ${DW_PROFILE:=${TMPDIR:-/tmp}/deepwater-test-profile}
: ${DW_CACHE_DIR:=${TMPDIR:-/tmp}/deepwater-test-cache}
export DW_PROFILE DW_CACHE_DIR
BIN=$BUILD/Deepwater.app/Contents/MacOS/Deepwater
if [[ -x $BIN ]] && otool -L $BIN 2>/dev/null | grep -q QtCore; then   # the Qt build (links Qt), not a Tauri bundle
  LANGARG=(); [[ -n $DW_LANG ]] && LANGARG=(--lang $DW_LANG); [[ -n $DW_THEME ]] && LANGARG+=(--theme $DW_THEME)
  perl -e "alarm $(( DELAY / 1000 + 25 )); exec @ARGV" $BIN $LANGARG --page $PAGE --size $SIZE --screenshot $OUT --delay $DELAY
  exit
fi
if [[ $OSTYPE == darwin* ]]; then
  # a Tauri bundle given as the build dir (…/bundle/macos), else the default one
  TB=''; [[ -x $BUILD/Deepwater.app/Contents/MacOS/deepwater ]] && TB=$BUILD/Deepwater.app/Contents/MacOS/deepwater
  exec perl -e "alarm $(( DELAY / 1000 + 55 )); exec @ARGV" zsh $ROOT/tauri/tools/app-shot.sh $PAGE $OUT $DELAY $SIZE $TB
fi
LANGARG=(); [[ -n $DW_LANG ]] && LANGARG=(--lang $DW_LANG); [[ -n $DW_THEME ]] && LANGARG+=(--theme $DW_THEME)
cd $ROOT/tauri && exec node tools/shot.mjs $PAGE ${OUT:A} $DELAY $SIZE $LANGARG
