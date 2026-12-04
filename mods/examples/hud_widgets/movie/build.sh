#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")"
haxe -cp . -main Main -swf widgets.swf -swf-version 10 -D swf-header=1920:1080:30:000000 -D no-swf-compress \
  -D swf-script-timeout=5 --macro 'addGlobalMetadata("flash.Boot", "@:build(WidgetsBuild.rootFields())", false)' "$@"
python3 -I ../../../../crates/palmetto/menu/swf2gfx.py widgets.swf widgets.gfx
printf 'widgets.gfx: %s bytes, header %s\n' "$(wc -c < widgets.gfx | tr -d ' ')" "$(head -c 3 widgets.gfx)"
