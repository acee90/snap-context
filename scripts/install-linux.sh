#!/usr/bin/env bash
set -euo pipefail

if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
  printf '%s\n' '이 설치 프로그램은 Linux 64비트(x86_64) PC에서 사용할 수 있습니다.' >&2
  exit 1
fi

data_dir=${XDG_DATA_HOME:-"$HOME/.local/share"}
if [[ "$data_dir" != /* ]]; then
  data_dir="$HOME/.local/share"
fi

app_dir="$data_dir/captr"
menu_dir="$data_dir/applications"
asset_name=Captr-linux-x64.AppImage
app_image="$app_dir/$asset_name"
download_base="https://github.com/acee90/snap-context/releases/latest/download"

mkdir -p -- "$app_dir" "$menu_dir"
staging_dir=$(mktemp -d "$app_dir/.install.XXXXXX")
trap 'rm -rf -- "$staging_dir"' EXIT
download="$staging_dir/$asset_name"

printf '%s\n' 'GitHub에서 최신 Captr를 다운로드합니다…'
download_release() {
  if command -v curl >/dev/null 2>&1; then
    curl --fail --location --retry 2 --output "$download" "$download_base/$1"
  else
    wget --output-document="$download" "$download_base/$1"
  fi
}
icon_member=usr/share/icons/hicolor/128x128/apps/captr.png
if ! download_release "$asset_name"; then
  # The latest public release may still predate the rename.
  download_release SnapContext-linux-x64.AppImage
  icon_member=usr/share/icons/hicolor/128x128/apps/snap-context.png
fi
test -s "$download"
chmod 755 -- "$download"

icon_name=camera-photo
if (cd "$staging_dir" && "$download" --appimage-extract "$icon_member" >/dev/null) &&
   [[ -s "$staging_dir/squashfs-root/$icon_member" ]]; then
  icon_name=captr
  install -Dm644 -- "$staging_dir/squashfs-root/$icon_member" \
    "$data_dir/icons/hicolor/128x128/apps/$icon_name.png"
fi

# The desktop entry parser unescapes the value before parsing the Exec argument.
exec_path=$(printf '%s' "$app_image" | sed \
  -e 's/\\/\\\\\\\\/g' \
  -e 's/["`$]/\\\\&/g' \
  -e 's/%/%%/g')
cat > "$staging_dir/snapcontext.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Captr
Comment=Capture and share screenshots
Comment[ko]=화면을 찍고 캡처를 첨부합니다
Exec="$exec_path" --appimage-extract-and-run
Icon=$icon_name
Terminal=false
Categories=Utility;
EOF

mv -fT -- "$download" "$app_image"
mv -fT -- "$staging_dir/snapcontext.desktop" "$menu_dir/snapcontext.desktop"

printf '\n설치가 끝났습니다. 앱 메뉴에서 Captr를 검색해 여세요.\n'
printf '터미널에서 바로 열기\n  %q --appimage-extract-and-run\n' "$app_image"
