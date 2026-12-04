#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")"
haxe -cp . -main Menu -swf menu.swf -swf-version 10 -D swf-header=1920:1080:30:000000 -D no-swf-compress \
  -D swf-script-timeout=5 --macro 'addGlobalMetadata("flash.Boot", "@:build(MenuBuild.rootFields())", false)' "$@"
python3 -I swf2gfx.py menu.swf menu.gfx
printf 'menu.gfx: %s bytes, header %s\n' "$(wc -c < menu.gfx | tr -d ' ')" "$(head -c 3 menu.gfx)"
