<p align="center">
  <img src="src-tauri/icons/128x128.png" width="72" height="72" alt="">
</p>
<h1 align="center">Captr</h1>
<p align="center"><strong>화면을 찍고, 필요한 순간에 바로 붙여넣으세요.</strong></p>
<p align="center">
  캡처하면 그림 파일이 저장되고 곧바로 붙여넣을 수 있습니다.<br>
  여러 장을 찍었다면 최근 캡처에서 필요한 것만 골라 메일이나 채팅에 첨부하세요.
</p>
<p align="center">
  <a href="#windows">Windows 설치</a> ·
  <a href="#macos">macOS 설치</a> ·
  <a href="#linux">Linux 설치</a> ·
  <a href="#첫-캡처-해보기">첫 캡처 해보기</a>
</p>

## 설치하기

최신 릴리스에서 운영체제에 맞는 파일을 선택하세요. 이름 변경 전 릴리스에는 SnapContext로 표시됩니다.

### Windows

**[Windows 설치 파일 다운로드 (.exe)](https://github.com/acee90/snap-context/releases/latest)** · 64비트(x64) PC용

1. **다운로드** 폴더에서 `Captr-windows-x64-setup.exe`를 두 번 클릭합니다.
2. 설치 화면을 따라 설치를 마칩니다. **시작 메뉴**에서 `Captr`를 검색해 엽니다.

설치 파일은 미서명 상태입니다. **Windows의 PC 보호** 화면이 나오면, 위 다운로드 링크로 받은 파일인지 확인한 뒤 **추가 정보 → 실행**을 선택할 수 있습니다.

### macOS

**[Mac 설치 파일 다운로드 (.dmg)](https://github.com/acee90/snap-context/releases)** · Apple Silicon(M1 이상), macOS 12.3 이상

Mac 설치 파일은 일부 버전에만 있습니다. 목록에서 `Captr-macos-arm64.dmg`가 있는 가장 최근 버전을 받으세요.

Mac이 Apple Silicon 모델인지 모르겠다면 ** → 이 Mac에 관하여**에서 칩 이름을 확인하세요.

1. **다운로드** 폴더에서 `Captr-macos-arm64.dmg`를 두 번 클릭합니다.
2. 열린 창에서 **Captr**를 **응용 프로그램** 폴더에 끌어다 놓습니다. Finder의 **응용 프로그램**에서 Captr를 엽니다.
3. 첫 캡처 때 macOS가 화면 기록 권한을 요청하면 Captr에 허용해 주세요. macOS 버전에 따라 **화면 기록** 또는 **화면 및 시스템 오디오 녹음**으로 표시됩니다. 허용 후 앱을 다시 열라는 메시지가 뜨면 재실행합니다. [화면 기록 권한 안내](https://support.apple.com/ko-kr/guide/mac-help/mchld6aa7d23/27/mac/27)

Mac 앱에는 임시 서명이 적용되어 있습니다. 위 링크로 받은 앱이 첫 실행 때 차단되면, 앱 열기를 시도한 뒤 **시스템 설정 → 개인정보 보호 및 보안 → 그래도 열기**를 선택할 수 있습니다. macOS 12에서는 **시스템 환경설정 → 보안 및 개인 정보 보호 → 일반**에서 열기 옵션을 찾으세요. [Apple의 앱 열기 안내](https://support.apple.com/ko-kr/102445)

### Linux

Ubuntu 24.04에서 빌드한 Linux 64비트(x86_64) 버전입니다. 앱 메뉴에서 **터미널**을 검색해 열고, 아래 명령을 복사해 붙여넣은 뒤 `Enter`를 누르세요. Ubuntu 터미널에서는 `Ctrl + Shift + V`로 붙여넣을 수 있습니다.

```sh
bash -c '
set -e
url=https://raw.githubusercontent.com/acee90/snap-context/main/scripts/install-linux.sh
if command -v curl >/dev/null 2>&1; then
  installer=$(curl -fsSL "$url")
else
  installer=$(wget -qO- "$url")
fi
bash -c "$installer"
'
```

설치가 끝나면 **앱 메뉴**에서 `Captr`를 검색해 엽니다. 관리자 권한 없이 현재 계정에 설치됩니다. 업데이트할 때는 앱을 종료하고 같은 명령을 다시 실행하세요. [설치 스크립트 보기](scripts/install-linux.sh) · [AppImage 다운로드](https://github.com/acee90/snap-context/releases/latest)

Ubuntu의 기본 화면 방식인 Wayland에서는 두 가지가 다릅니다. X11 세션(로그인 화면의 톱니바퀴 → **Ubuntu on Xorg**)에서는 필요 없습니다.

- **화면 캡처 권한:** 첫 캡처 때 스크린샷 권한을 물으면 **허용**을 누르세요. 거부하면 다시 묻지 않으므로, 아래 명령으로 초기화한 뒤 다시 캡처하세요.

  ```sh
  gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.DeletePermission screenshot screenshot ""
  ```

- **캡처 단축키:** 앱 안에서 정한 전역 단축키가 동작하지 않습니다. **설정 → 키보드 → 바로 가기 보기 및 사용자 지정 → 사용자 지정 바로 가기**에 원하는 키를 추가하고, 명령에 Captr 실행 파일 경로와 `--capture`를 넣으세요. 위 방법으로 설치했다면 명령은 `sh -c "~/.local/share/captr/Captr-linux-x64.AppImage --appimage-extract-and-run --capture"`입니다.

## 첫 캡처 해보기

1. Captr를 열고 **새 캡처**를 누릅니다. 키보드에서 시작하려면 Windows·Linux는 `Ctrl + Shift + 7`, Mac은 `⌘ + Shift + 7`을 누르세요.
2. 화면에서 찍고 싶은 부분을 마우스로 드래그합니다. 잘못 잡았으면 다시 드래그하거나 마우스 오른쪽 버튼을 눌러 취소하세요. 창 하나나 화면 전체를 찍으려면 도구 막대에서 모드를 바꿀 수 있습니다. Mac에서는 전체 화면은 `1`, 창은 `2`, 영역은 `3`으로 선택합니다. `Esc`를 누르면 취소됩니다.
   - 마우스를 창 테두리나 화면 끝에 가까이 대면 시작할 위치가 파란 점으로 표시되고, 거기서 드래그를 시작하면 테두리에 딱 붙습니다. 끝나는 쪽도 가까워지면 붙습니다. `Alt`(Mac은 `⌥`)를 누르고 있으면 붙지 않습니다.
3. 영역 옆에 나타나는 버튼이나 키로 마무리합니다. 빨간 버튼이 캡처, 오른쪽이 복사, 왼쪽이 취소입니다.
   - **복사** (`Ctrl + C`, Mac은 `⌘ + C`): 클립보드에만 복사합니다. 파일과 목록에는 남지 않고, 오른쪽 아래에 알림이 잠깐 나타납니다.
   - **캡처** (`Enter`): 파일로 저장하고 클립보드에도 복사합니다. 오른쪽 아래에 미리보기가 나타납니다.
   - 전체 화면 모드에서는 고를 영역이 없으므로 바로 키를 누르면 됩니다. 화면을 클릭해도 캡처됩니다.
4. 채팅이나 메일에서 `Ctrl + V` 또는 `⌘ + V`를 누르면 방금 찍은 이미지를 붙여넣을 수 있습니다. **캡처**한 이미지를 파일로 첨부하려면 화면 오른쪽 아래에 7초 동안 나타나는 작은 이미지를 첨부할 곳으로 끌어다 놓으세요. [캡처 도구 막대](docs/capture.png)
   - 마우스를 올려 두면 사라지지 않습니다. 다음 캡처를 시작하면 새로 찍은 이미지로 바뀝니다. 여러 장을 한 번에 첨부하려면 **최근 캡처**에서 선택해 끌어다 놓으세요.
5. 계속 두고 싶은 캡처는 작은 이미지 아래의 **저장**을 누르세요. 저장하지 않은 캡처는 자동으로 정리됩니다.

### 찍어 둔 화면 다시 쓰기

시스템 트레이 메뉴에서 **Captr 열기**를 누르면 최근 캡처가 열립니다. **새 캡처**로 바로 캡처하거나 **종료**로 앱을 종료할 수 있습니다. 메뉴 오른쪽에는 현재 등록된 단축키가 표시되며, 설정에서 변경하면 바로 반영됩니다.

**최근 캡처**는 Windows·Linux에서 `Ctrl + Shift + 8`, Mac에서 `⌘ + Shift + 8`로 엽니다. 상단에서 파일명, 앱, 날짜, 본문 텍스트를 검색할 수 있습니다. 파일명, 앱, 본문은 `ㅌㅅ ㄱㅈ`처럼 초성으로도 찾을 수 있습니다. `어제 본 토스 결제 화면`처럼 문장으로 입력해도 되며, 모두 맞는 캡처가 없으면 가장 많이 맞는 캡처를 보여 줍니다. 격자 아이콘으로 썸네일 크기와 표시할 정보를 함께 바꿀 수 있습니다.

- **작게**는 이미지와 이름만 표시합니다.
- **보통**은 촬영 시각과 저장 상태 또는 자동 삭제까지 남은 시간을 함께 표시합니다.
- **크게**는 앱 이름과 이미지 해상도까지 표시합니다.

어느 크기에서든 이름 위에 마우스를 올리면 정확한 삭제 일시 등 상세 정보를 볼 수 있습니다.

최근 캡처를 열면 하루 안에 찍은 캡처 중 가장 최신 캡처가 선택되어 있습니다. 이미지나 이름을 클릭하면 그 한 장만 선택됩니다. 여러 장을 선택하려면 모서리의 체크 버튼이나 `Ctrl + 클릭`(Mac은 `⌘ + 클릭`)으로 더하거나, `Shift + 클릭`으로 범위를 고르거나, 빈 공간이나 촬영 시간에서 드래그하세요. 한 장을 선택하고 **복사** 또는 `Ctrl + C`(Mac은 `⌘ + C`)로 복사하세요. 여러 장을 첨부하려면 선택한 이미지 중 하나를 채팅이나 메일의 첨부 영역으로 끌어다 놓으세요.

<p align="center">
  <img src="docs/history.png" width="360" alt="Captr 최근 캡처에서 이미지 두 장을 선택한 화면">
</p>

새 캡처는 Mac에서 **데스크탑**, Windows·Linux에서 **그림 → Screenshots** 폴더에 PNG로 저장됩니다. 저장하지 않은 캡처는 찍은 지 하루가 지나면 **그림 → Captr → Archive** 폴더로 옮겨집니다. 기존 **그림 → SnapContext** 폴더가 있으면 이전 파일과 Archive 폴더를 그대로 사용합니다.

찍은 캡처는 먼저 임시로 저장됩니다. 검색창 아래에서 세 가지로 나눠 볼 수 있습니다.

| 보기 | 들어 있는 캡처 | 자동 삭제 |
|---|---|---|
| **최근** | 하루 안에 찍은 캡처 | 저장하지 않으면 하루 뒤 아카이브로 이동 |
| **저장됨** | **저장**을 누른 캡처 | 하지 않음 |
| **아카이브** | 저장하지 않고 하루가 지난 캡처 | 30일 뒤 휴지통으로 이동 |

**최근**에서 검색하면 저장한 캡처까지 함께 찾고, 아카이브는 **아카이브**에서만 찾습니다. 아카이브에서 **저장**을 누르면 파일이 원래 캡처 폴더로 돌아옵니다. [전체 릴리스 및 변경 사항](https://github.com/acee90/snap-context/releases)

이미지를 편집해 저장하면 그 캡처도 저장한 것으로 처리합니다.

디자인 시안은 [미리보기 HTML](docs/ui-preview.html)과 [비교 영상](docs/ui-comparison.gif)에서 확인할 수 있습니다.

### 한 창에서 미리보기, 주석 편집, 텍스트 복사

`Space`로 열면 이미지에서 바로 글자를 선택할 수 있습니다. 상단에서 **사각형**, **화살표**, **모자이크**, **번호**를 선택해 주석을 추가하고, **텍스트**를 누르면 다시 글자를 선택할 수 있습니다. `E`로 열면 사각형 도구가 먼저 선택됩니다. 창 안에서 `E`를 누르면 글자 선택과 마지막 주석 도구 사이를 전환합니다.

주석을 그린 후 **저장 및 복사**(`Enter`)를 누르면 원본을 덮어쓰고, **사본 저장**(`Shift + Enter`)을 누르면 새 파일로 저장합니다. 두 경우 모두 편집한 이미지가 클립보드에 복사됩니다. 주석이 없으면 `Enter`로 원본 이미지를 복사합니다.

처음에는 원본 이미지 한 픽셀을 화면 한 픽셀로 표시하는 **100%** 배율로 열립니다. 창보다 큰 이미지는 스크롤하거나 하단 배율 메뉴에서 **맞춤**을 선택해 전체를 볼 수 있습니다. 배율은 앱을 다시 실행해도 유지됩니다.

하단의 **−**와 **+** 버튼이나 `Ctrl`을 누른 채 마우스 휠을 돌려 배율을 조절하세요. `Ctrl + 0`으로 100%로 돌아갑니다. Mac에서는 `Ctrl` 대신 `⌘`를 사용합니다.

1. **최근 캡처**에서 이미지를 선택하고 `Space`를 누릅니다. 바로 주석을 달려면 이미지를 두 번 클릭하거나 `E`를 누르세요. 사진 뷰어 같은 기본 앱으로 열려면 우클릭해 **기본 앱으로 열기**를 선택합니다. 창 가장자리나 오른쪽 아래 손잡이를 드래그하면 크기를 조절할 수 있습니다. 앱을 종료하기 전까지 마지막 창 크기를 기억합니다.
2. 텍스트 인식이 끝나면 이미지 위에서 원하는 글자를 드래그하세요. 하단에 나타난 내용을 확인하고 **선택 복사** 또는 `Ctrl + C`(Mac은 `⌘ + C`)를 누릅니다.
3. 선택한 글자가 없을 때 **텍스트 복사**를 누르거나 `T`를 누르면 원본의 전체 텍스트가 복사됩니다. 저장 전에는 모자이크 아래의 원본 글자도 포함됩니다. `Space`나 `Esc`로 미리보기를 닫습니다.

글자가 작거나 기울어져 있으면 인식된 내용과 선택 위치가 원본과 다를 수 있습니다.

### 여러 장에 주석 달기

1. **최근 캡처**에서 두 장 이상 선택하고 `E`를 누르거나 **주석 편집**을 클릭합니다.
2. 하단 썸네일 또는 `←` `→` 키로 이동합니다. 주석을 추가한 이미지에는 체크가 표시됩니다. 실행 취소와 다시 실행은 이미지별로 적용됩니다.
3. **전체 사본 저장**을 누르면 주석이 없는 이미지까지 선택한 모든 캡처의 사본이 만들어집니다. 원본과 클립보드는 그대로 유지됩니다.
4. 최근 캡처에서 자동 선택된 사본 하나를 끌면 전체 사본을 함께 첨부할 수 있습니다.

저장 중 오류가 나면 편집기를 닫지 않고 다시 저장하세요. 이미 저장한 이미지에 변경이 없으면 해당 사본을 재사용합니다.

### 자동 태깅으로 화면 특징까지 찾기 (선택)

AI가 화면 유형, 색감, 서비스 이름을 태그로 달아 `저번에 본 다크모드 가격표`처럼 화면에 글자로 없는 특징으로도 찾을 수 있습니다. **기본으로 꺼져 있으며, 켜면 캡처 이미지가 외부 AI 서비스로 전송됩니다.**

연결하면 `다크모드 가격표`, `결제 에러 화면`, `피그마 시안`처럼 기억나는 특징으로 찾을 수 있습니다. 기본 모델의 비용은 가상 화면 시험에서 캡처 1,000장에 약 200원이었고, 크레딧 충전 수수료는 별도입니다. 연결하지 않아도 캡처, 편집, 이미지 속 글자 검색은 그대로 쓸 수 있습니다.

1. 오른쪽 위 **설정**에서 **자동 태깅** 탭을 열고 안내를 읽은 뒤 전송에 동의합니다.
2. **OpenRouter 연결**을 누르고 브라우저에서 로그인해 허용합니다. 요금은 자신의 OpenRouter 계정에 청구됩니다. 키의 사용 한도는 $5로 제안되며 바꿀 수 있습니다.
3. **저장**한 캡처만 태깅합니다. 모아 두었다가 8장이 쌓이거나 하루가 지나면 한꺼번에 태깅합니다. 바로 태깅하려면 설정에서 **지금 태깅**을 누르세요. 거의 같은 캡처는 한 번만 보내고 태그를 함께 쓰며, 단색 화면은 보내지 않아 요금을 아낍니다. 저장한 뒤 10분 동안은 자동으로 보내지 않으니, 가릴 내용이 있으면 그 전에 모자이크로 덮어쓰거나 삭제하세요. 태깅하지 않을 앱도 설정에서 정할 수 있습니다.

AI가 단 태그가 틀리거나 부적절하면 설정의 **태그 문제 신고**로 알려 주세요. 공개 게시판이 열리며 앱 버전과 AI 모델 이름만 미리 채워집니다.

보내는 정보와 보관 조건은 [개인정보처리방침](PRIVACY.md)에서 확인하세요.

<details>
<summary>개발 및 릴리스</summary>

Node.js 22.12 이상, 최신 안정 버전 Rust와 운영체제별 개발 도구가 필요합니다. [Tauri 개발 환경 준비](https://v2.tauri.app/start/prerequisites/)

Ubuntu에서는 Tauri 기본 의존성과 화면 캡처용 개발 패키지를 설치합니다.

```sh
sudo apt-get install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev \
  libclang-dev libxcb1-dev libxrandr-dev libdbus-1-dev libwayland-dev \
  libegl-dev libgbm-dev libpipewire-0.3-dev libspa-0.2-dev
pkg-config --modversion libpipewire-0.3 libspa-0.2 gbm
```

```sh
npm ci
npm run tauri dev
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

`main`에 반영된 Conventional Commits를 바탕으로 release-please가 버전과 변경 기록을 갱신하는 PR을 엽니다. 이 PR을 병합하면 GitHub Actions가 태그에서 Windows와 Linux 설치 파일을 빌드하고, 두 파일이 모두 준비되면 릴리스를 공개합니다. macOS는 [Build macOS 워크플로](https://github.com/acee90/snap-context/actions/workflows/macos-build.yml)를 수동으로 실행할 때만 빌드하며, `release_tag`를 지정하면 그 릴리스에 설치 파일을 추가합니다. 실패한 초안은 [릴리스 워크플로](https://github.com/acee90/snap-context/actions/workflows/release.yml)에 `release_tag`를 지정해 다시 빌드할 수 있습니다.

### Microsoft Store 제출용 MSIX

Windows x64에서 PowerShell 7과 Windows SDK의 MakeAppx를 설치한 뒤 `npm run build:msix`를 실행합니다. 결과는 `src-tauri/target/store/`에 생성됩니다. GitHub Actions 릴리스 빌드에서는 `store-captr-x64` 아티팩트를 내려받아 압축을 풀면 됩니다.

파트너 센터에서 **Captr → 제출 → 패키지**에 서명 전 `.msix` 파일을 올립니다. 일반 배포용 설치 파일은 GitHub Releases에서 제공합니다. Store 패키지에는 WebView2 런타임이 포함되지 않으므로 실행 환경에 Microsoft Edge WebView2 Runtime이 필요합니다.

[Store 버전 규칙](https://learn.microsoft.com/windows/apps/publish/publish-your-app/package-version-numbering)에 맞춰 앱 버전의 첫 숫자에 1을 더하고 마지막 숫자를 0으로 둡니다. 앱 버전 `0.2.0`은 MSIX 버전 `1.2.0.0`이 됩니다.

`runFullTrust` 사용 사유가 필요한 경우 다음 설명을 사용할 수 있습니다.

> Captr is a Win32 desktop app that uses global keyboard shortcuts and a system tray icon to start user-initiated screen captures. It uses desktop APIs to display selection overlays, save screenshots locally, and copy images and recognized text to the clipboard. It does not require administrator privileges.

### Microsoft Store 자동 제출

GitHub 릴리스가 공개되면 `store` 작업이 MSIX를 파트너 센터에 올리고 인증을 요청합니다. Store 설명, 스크린샷, 연령 등급은 마지막으로 게시된 제출 내용을 그대로 사용합니다. 처음 한 번 다음을 설정합니다.

1. 파트너 센터 **계정 설정 → 사용자 관리 → Microsoft Entra 애플리케이션**에서 애플리케이션을 만들고 **관리자** 역할을 준 뒤 키(클라이언트 비밀)를 발급합니다.
2. GitHub 저장소 **Settings → Environments**에 `microsoft-store` 환경을 만들고 다음 비밀 값을 환경에 등록합니다.

| 이름 | 값 |
|---|---|
| `PARTNER_CENTER_TENANT_ID` | 테넌트 ID |
| `PARTNER_CENTER_CLIENT_ID` | 애플리케이션(클라이언트) ID |
| `PARTNER_CENTER_CLIENT_SECRET` | 발급한 키 |
| `PARTNER_CENTER_SELLER_ID` | **계정 설정 → 법률 정보 → 판매자 ID** |

3. **Settings → Secrets and variables → Actions → Variables**에 저장소 변수 `STORE_PRODUCT_ID`를 추가하고 **Captr → 제품 관리 → 제품 ID**(`9N…`로 시작하는 Store ID)를 넣습니다. 환경 변수가 아니라 저장소 변수여야 합니다.

`STORE_PRODUCT_ID`가 없으면 Store 제출은 건너뜁니다. 제출 전에 직접 승인하려면 환경에 **Required reviewers**를 지정하세요. 제출이 실패하면 GitHub 릴리스는 유지되므로 실패한 실행의 `store` 작업만 다시 실행하면 됩니다. 파트너 센터에 진행 중인 제출이 남아 있으면 먼저 삭제해야 합니다.

[제품 기획서](captr-project-spec.md)

</details>
