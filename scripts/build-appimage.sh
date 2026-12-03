#!/usr/bin/env bash
# Makes the AppImage on Ubuntu 24.04, from an app that is already built:
#   scripts/build-appimage.sh <app> <tools folder> <output file>
# The tools folder holds linuxdeploy-x86_64.AppImage, linuxdeploy-plugin-gtk.sh,
# appimagetool-x86_64.AppImage and runtime-x86_64. Nothing is downloaded.
set -euo pipefail
app="$(realpath "$1")"; tools="$(realpath "$2")"; out="$(realpath -m "$3")"
here="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
export APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1 ARCH=x86_64 DEPLOY_GTK_VERSION=3
export LINUXDEPLOY="$tools/linuxdeploy-x86_64.AppImage"
chmod +x "$tools"/*
dir="$work/AppDir"; lib=/usr/lib/x86_64-linux-gnu; wk="$lib/webkit2gtk-4.1"

cat > "$work/momw-tools-gui.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=MOMW Tools GUI
Comment=Install Modding-OpenMW.com mod lists
Exec=momw-tools-gui
Icon=momw-tools-gui
Categories=Game;
Terminal=false
EOF
cp "$here/src-tauri/icons/128x128.png" "$work/momw-tools-gui.png"

# The web view starts helper programs, so they have to come along.
mkdir -p "$dir$wk"
cp -r "$wk/WebKitNetworkProcess" "$wk/WebKitWebProcess" "$wk/WebKitGPUProcess" "$wk/injected-bundle" "$dir$wk/"
"$LINUXDEPLOY" --appdir "$dir" --executable "$app" \
  --desktop-file "$work/momw-tools-gui.desktop" --icon-file "$work/momw-tools-gui.png" \
  --deploy-deps-only "$dir$wk" --deploy-deps-only "$dir$wk/injected-bundle"
bash "$tools/linuxdeploy-plugin-gtk.sh" --appdir "$dir"
rm -rf "$dir/usr/lib/girepository-1.0"

# The helpers are found from the current folder, which AppRun sets.
sed -i "s|$wk|././${wk#/usr}|g" "$dir"/usr/lib/libwebkit2gtk-4.1.so.0
if grep -aq "$wk" "$dir"/usr/lib/libwebkit2gtk-4.1.so.0; then echo "A path was not changed"; exit 1; fi
# These must match the system's graphics drivers.
rm -f "$dir"/usr/lib/libwayland-client.so* "$dir"/usr/lib/libwayland-server.so*
mkdir -p "$dir/usr/lib/gio-empty"

# Our own start script, which keeps the settings other programs need.
hook="$(sed '/^#!/d' "$dir/apprun-hooks/linuxdeploy-plugin-gtk.sh")"
rm -rf "$dir/apprun-hooks" "$dir/AppRun" "$dir/AppRun.wrapped"
{
cat <<'EOF'
#!/usr/bin/env bash
APPDIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
export APPDIR
for n in PATH LD_LIBRARY_PATH XDG_DATA_DIRS GTK_DATA_PREFIX GTK_THEME GDK_BACKEND \
  GSETTINGS_SCHEMA_DIR GI_TYPELIB_PATH GTK_EXE_PREFIX GTK_PATH GTK_IM_MODULE_FILE \
  GDK_PIXBUF_MODULE_FILE GIO_MODULE_DIR GTK_MODULES WEBKIT_DISABLE_DMABUF_RENDERER; do
  export "MOMW_WAS_$n=${!n-}"
done
EOF
echo "$hook"
cat <<'EOF'
export GIO_MODULE_DIR="$APPDIR/usr/lib/gio-empty"
# The system's add-ons don't fit the GTK in here.
unset GTK_MODULES
# The web view stays blank with some graphics drivers otherwise (seen on Mint 22 in VirtualBox).
export WEBKIT_DISABLE_DMABUF_RENDERER="${WEBKIT_DISABLE_DMABUF_RENDERER-1}"
export PATH="$APPDIR/usr/opener:$PATH"
cd "$APPDIR/usr" || exit 1
exec "$APPDIR/usr/bin/momw-tools-gui" "$@"
EOF
} > "$dir/AppRun"
mkdir -p "$dir/usr/opener"
cat > "$dir/usr/opener/xdg-open" <<'EOF'
#!/usr/bin/env bash
# Opens pages and folders without the AppImage's own settings.
for v in "${!MOMW_WAS_@}"; do
  n="${v#MOMW_WAS_}"
  if [ -n "${!v}" ]; then export "$n=${!v}"; else unset "$n"; fi
  unset "$v"
done
unset APPDIR APPIMAGE ARGV0 OWD
cd "${HOME:-/}" || cd /
exec xdg-open "$@"
EOF
chmod +x "$dir/AppRun" "$dir/usr/opener/xdg-open"

"$tools/appimagetool-x86_64.AppImage" --no-appstream --runtime-file "$tools/runtime-x86_64" "$dir" "$out"
