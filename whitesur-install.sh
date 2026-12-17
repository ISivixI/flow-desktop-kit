#!/bin/bash
# Replicates WhiteSur's install.sh for the default (blue) WhiteSur + WhiteSur-dark variants.
set -eo pipefail
SRC_DIR="$1"; dest="$HOME/.local/share/icons"; name=WhiteSur
mkdir -p "$dest"
# base
T="$dest/$name"; rm -rf "$T"; mkdir -p "$T/status"
cp -r "$SRC_DIR/src/index.theme" "$T"
cp -r "$SRC_DIR"/src/{actions,animations,apps,categories,devices,emotes,emblems,mimes,places,preferences} "$T"
cp -r "$SRC_DIR"/src/status/{16,22,24,32,symbolic} "$T/status"
rm -rf "$T"/places/scalable/user-trash{'','-full'}-dark.svg
cp -r "$SRC_DIR"/links/{actions,apps,categories,devices,emotes,emblems,mimes,places,status,preferences} "$T"
# dark
T="$dest/$name-dark"; rm -rf "$T"; mkdir -p "$T"/{apps,categories,emblems,devices,mimes,places,status}
cp -r "$SRC_DIR/src/index.theme" "$T"; sed -i "s/WhiteSur/WhiteSur-dark/g" "$T/index.theme"
cp -r "$SRC_DIR"/src/actions "$T"
cp -r "$SRC_DIR"/src/apps/{16,22,32,symbolic} "$T/apps"
cp -r "$SRC_DIR"/src/categories/{22,symbolic} "$T/categories"
cp -r "$SRC_DIR"/src/emblems/symbolic "$T/emblems"
cp -r "$SRC_DIR"/src/mimes/symbolic "$T/mimes"
cp -r "$SRC_DIR"/src/devices/{16,22,24,32,symbolic} "$T/devices"
cp -r "$SRC_DIR"/src/places/{16,22,24,scalable,symbolic} "$T/places"
cp -r "$SRC_DIR"/src/status/symbolic "$T/status"
mv -f "$T"/places/scalable/user-trash-dark.svg "$T"/places/scalable/user-trash.svg
mv -f "$T"/places/scalable/user-trash-full-dark.svg "$T"/places/scalable/user-trash-full.svg
sed -i "s/#363636/#dedede/g" "$T"/{actions,devices,places}/{16,22,24}/*.svg
sed -i "s/#363636/#dedede/g" "$T"/apps/{16,22,32}/*.svg
sed -i "s/#363636/#dedede/g" "$T"/categories/22/*.svg
sed -i "s/#363636/#dedede/g" "$T"/{actions,devices}/32/*.svg
sed -i "s/#363636/#dedede/g" "$T"/{actions,apps,categories,emblems,devices,mimes,places,status}/symbolic/*.svg
cp -r "$SRC_DIR"/links/actions/{16,22,24,32,symbolic} "$T/actions"
cp -r "$SRC_DIR"/links/devices/{16,22,24,32,symbolic} "$T/devices"
cp -r "$SRC_DIR"/links/places/{16,22,24,scalable,symbolic} "$T/places"
cp -r "$SRC_DIR"/links/apps/{16,22,32,symbolic} "$T/apps"
cp -r "$SRC_DIR"/links/categories/{22,symbolic} "$T/categories"
cp -r "$SRC_DIR"/links/emblems/symbolic "$T/emblems"
cp -r "$SRC_DIR"/links/mimes/symbolic "$T/mimes"
cp -r "$SRC_DIR"/links/status/symbolic "$T/status"
cd "$dest"
for d in animations emotes preferences; do ln -s ../$name/$d $name-dark/$d; done
for d in categories/32 emblems/16 emblems/22 emblems/24 mimes/16 mimes/22 mimes/scalable apps/scalable devices/scalable status/16 status/22 status/24 status/32; do ln -s ../../$name/$d $name-dark/$d; done
for T in "$dest/$name" "$dest/$name-dark"; do
  (cd "$T"; for d in actions animations apps categories devices emotes emblems mimes places preferences status; do ln -sf $d $d@2x; done)
  gtk-update-icon-cache -q "$T" || true
done
echo done; du -sh "$dest/$name" "$dest/$name-dark"
