# SnapContext

**화면을 찍고, 필요한 캡처를 골라 바로 첨부하세요.**

SnapContext는 여러 장의 스크린샷을 찍어 채팅이나 메일에 첨부하는 일을 줄여 주는 데스크톱 앱입니다. 캡처하면 PNG가 저장되고 이미지가 클립보드에 복사됩니다. 이전에 찍은 화면은 최근 캡처에서 다시 찾아 쓸 수 있습니다.

## 다운로드

| 운영체제 | 최신 버전 | 설치 및 실행 |
| --- | --- | --- |
| Windows x64 | [설치 프로그램 (.exe)](https://github.com/acee90/snap-context/releases/latest/download/SnapContext-windows-x64-setup.exe) | 다운로드한 설치 프로그램을 실행합니다. |
| Linux x64 | [AppImage](https://github.com/acee90/snap-context/releases/latest/download/SnapContext-linux-x64.AppImage) | `chmod +x SnapContext-linux-x64.AppImage`로 실행 권한을 부여한 뒤 엽니다. Ubuntu 24.04에서 빌드합니다. 전역 단축키는 X11 세션에서 사용할 수 있습니다. |
| macOS 12.3+ · Apple Silicon | [디스크 이미지 (.dmg)](https://github.com/acee90/snap-context/releases/latest/download/SnapContext-macos-arm64.dmg) | DMG를 열고 앱을 응용 프로그램 폴더로 옮깁니다. 처음 캡처할 때 시스템 설정에서 화면 기록을 허용합니다. |

Windows 설치 프로그램은 배포용 인증서 서명 없이 제공되며, macOS 앱에는 임시 서명이 적용되어 있습니다. macOS 첫 실행 시 Gatekeeper에서 열기 확인이 필요할 수 있습니다. [전체 릴리스 및 변경 사항](https://github.com/acee90/snap-context/releases)

## 캡처하고 첨부하기

![SnapContext의 최근 캡처 창에서 두 장을 선택한 모습](docs/history.png)

1. **캡처 단축키**를 누르고 찍을 모니터에서 영역을 드래그합니다. 창 모드와 전체 화면 모드에서는 찍을 창이나 모니터를 클릭합니다. `Esc`로 취소할 수 있습니다.
2. 캡처 직후에는 `Ctrl+V` 또는 `⌘+V`로 이미지를 붙여넣을 수 있습니다. 방금 찍은 PNG를 파일로 첨부하려면 오른쪽 아래에 나타나는 썸네일을 첨부 영역으로 끌어 놓으세요.
3. **최근 캡처**에서는 파일명·앱·날짜로 검색할 수 있습니다. 썸네일을 클릭하면 다시 복사하고, 여러 장을 체크한 뒤 선택한 썸네일을 끌면 PNG를 한 번에 첨부할 수 있습니다. `Space`로 미리보기를 열고, 더블클릭으로 기본 이미지 앱에서 엽니다.

| 동작 | Windows · Linux | macOS |
| --- | --- | --- |
| 캡처 시작 | `Ctrl+Shift+7` | `⌘+Shift+7` |
| 최근 캡처 열기 | `Ctrl+Shift+8` | `⌘+Shift+8` |
| 캡처 모드 | `1` 사각형 · `2` 창 · `3` 전체 화면 · `4` 자유형 | `3` 전체 화면 · `4` 영역 · 영역에서 `Space`로 창 선택 |

최근 캡처 창 오른쪽 위의 설정에서 전역 단축키를 바꿀 수 있습니다. [캡처 도구 막대](docs/capture.png) · [캡처 직후 썸네일](docs/saved.png)

## 캡처는 내 컴퓨터에 저장됩니다

- 그림 폴더의 `SnapContext/`에 `창 제목 01.png`처럼 저장합니다. 파일명에는 캡처 영역에서 가장 넓게 보이는 창의 제목을 사용합니다.
- 지난 24시간에 찍은 최근 5장은 `SnapContext/`에 두고, 나머지는 `Archive/`로 옮깁니다. 두 폴더의 캡처 모두 최근 캡처에서 찾을 수 있습니다.
- 30일이 지난 캡처는 휴지통으로 이동합니다. 계속 쓰고 싶은 이미지는 **보관**을 눌러 남길 수 있습니다. 보관을 해제하면 그날부터 30일을 다시 셉니다.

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

`main`에 반영된 Conventional Commits를 바탕으로 release-please가 버전과 변경 기록을 갱신하는 PR을 엽니다. 이 PR을 병합하면 GitHub Actions가 태그에서 운영체제별 설치 파일을 빌드하고, 세 파일이 모두 준비되면 릴리스를 공개합니다. 실패한 초안은 [릴리스 워크플로](https://github.com/acee90/snap-context/actions/workflows/release.yml)에 `release_tag`를 지정해 다시 빌드할 수 있습니다.

[제품 기획서](snapcontext-project-spec.md)

</details>
