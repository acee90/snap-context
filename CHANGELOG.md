# Changelog

## [0.4.0](https://github.com/acee90/snap-context/compare/v0.3.2...v0.4.0) (2026-12-30)


### ⚠ BREAKING CHANGES

* Linux 설치 파일을 더 이상 배포하지 않습니다.

### Features

* Linux 지원 중단 ([5db5813](https://github.com/acee90/snap-context/commit/5db58137bc811893227c6839b6192c3970827504))
* 더블클릭하면 편집 화면을 열고 기본 앱은 우클릭 메뉴로 이동 ([95dae9f](https://github.com/acee90/snap-context/commit/95dae9f30504fa3c0e524d26918b4eeaa45aaa19))
* 드래그를 시작하기 전에 자석이 붙을 위치 표시 ([#35](https://github.com/acee90/snap-context/issues/35)) ([026eedd](https://github.com/acee90/snap-context/commit/026eeddcc50524eb86e1768ba979c446f377871e)), closes [#20](https://github.com/acee90/snap-context/issues/20)
* 보관 기능 설명과 보관한 캡처만 보는 필터 추가 ([9c9ea57](https://github.com/acee90/snap-context/commit/9c9ea5771853ccfd825043bb9da58f24551e46b1))
* 복사와 캡처 나누기, 임시 캡처와 아카이브 ([5a0ffe4](https://github.com/acee90/snap-context/commit/5a0ffe4213f1102eeee5d2f5baf93af666829f66))
* 빨간 셔터 확정 막대와 복사 완료 알림 ([43808c8](https://github.com/acee90/snap-context/commit/43808c87b6a75c58cb714a55bfc8b7b164584436))
* 설정을 바꾸면 바로 저장 ([a167d28](https://github.com/acee90/snap-context/commit/a167d28fb3308428cc7094f68e5500e20e86580e))
* 영역 확정 막대를 빨간 셔터가 있는 어두운 막대로 변경 ([80accfe](https://github.com/acee90/snap-context/commit/80accfe452de2f6ae13c9761f3174f6837453a0a))
* 영역을 고른 뒤 복사하거나 캡처하기 ([7616f84](https://github.com/acee90/snap-context/commit/7616f84979b6ea6f3119734e6ce019727f0ffd24)), closes [#33](https://github.com/acee90/snap-context/issues/33)
* 영역을 드래그할 때 창 테두리와 화면 끝에 붙는 자석 추가 ([d7a93b2](https://github.com/acee90/snap-context/commit/d7a93b22d3fe8f209a84b0cad79073b61a9655f4)), closes [#20](https://github.com/acee90/snap-context/issues/20)
* 임시 캡처와 아카이브, 여러 장 끌어 넣기 ([6dcdc7e](https://github.com/acee90/snap-context/commit/6dcdc7eba5031cdc5ba43f6a6b3c3a74846aec08)), closes [#33](https://github.com/acee90/snap-context/issues/33)
* 캡처 셔터를 확정 막대 가운데에 크게 배치 ([cead646](https://github.com/acee90/snap-context/commit/cead6467ef7c7fbab021b6212f449eb4f6188f3f))
* 캡처 완료 화면에 셔터처럼 열리는 움직임 추가 ([62daf4c](https://github.com/acee90/snap-context/commit/62daf4c85f331780c4db1fd10434cb003b6d24cb))
* 캡처를 모아서 태깅하고 설정 탭과 새 아이콘 추가 ([#32](https://github.com/acee90/snap-context/issues/32)) ([43d8808](https://github.com/acee90/snap-context/commit/43d8808d3462a39eb031b014e021450a8bfd07ce))
* 확정 막대를 아이콘만 남기고 복사 완료 알림 추가 ([1c03878](https://github.com/acee90/snap-context/commit/1c03878ccd990020531621da315420e75a62eb8b))


### Bug Fixes

* Ubuntu Wayland에서 캡처 화면이 밀리는 문제 수정 ([7f88db3](https://github.com/acee90/snap-context/commit/7f88db36e3c8d4e17ebe4ee22dbe362ab4dc5b47))
* 캡처 후 화면의 가려짐과 대비, 안내 개선 ([24cea98](https://github.com/acee90/snap-context/commit/24cea98f95945ba80b5e008b84e53f6afb4e0525))

## [0.3.2](https://github.com/acee90/snap-context/compare/v0.3.1...v0.3.2) (2026-12-24)


### Features

* 자동 태깅 설정에 태그 문제 신고 링크 추가 ([#29](https://github.com/acee90/snap-context/issues/29)) ([44b1364](https://github.com/acee90/snap-context/commit/44b136435683c6459828cc0a8d06a17eb7e1b857))

## [0.3.1](https://github.com/acee90/snap-context/compare/v0.3.0...v0.3.1) (2026-12-24)


### Features

* OpenRouter 계정으로 캡처 자동 태깅 추가 ([#25](https://github.com/acee90/snap-context/issues/25)) ([556ac4d](https://github.com/acee90/snap-context/commit/556ac4dd80723add061b7e02a1800ecde5e78186)), closes [#21](https://github.com/acee90/snap-context/issues/21)
* 문장으로 캡처 찾기 추가 ([605ca29](https://github.com/acee90/snap-context/commit/605ca297c33514388fc9e95aa0806d6323c2edcc))
* 문장으로 캡처 찾기 추가 ([58cb1b7](https://github.com/acee90/snap-context/commit/58cb1b7a19ec006c131111c582066a58e1409468)), closes [#21](https://github.com/acee90/snap-context/issues/21)
* 최근 캡처를 열면 최신 캡처 선택, 클릭하면 한 장만 선택 ([#26](https://github.com/acee90/snap-context/issues/26)) ([1ee0278](https://github.com/acee90/snap-context/commit/1ee02785dc74bba2fa448994c98f205dfa6c6088))
* 캡처 초성 검색 추가 ([9470a29](https://github.com/acee90/snap-context/commit/9470a29a4acd31331cc9d74b4ba0b79e625244b7))
* 캡처 초성 검색 추가 ([ff3f31e](https://github.com/acee90/snap-context/commit/ff3f31efe7f3f312fe674fe33710bd559e0f3d0f)), closes [#21](https://github.com/acee90/snap-context/issues/21)


### Bug Fixes

* 편집 중 복사가 늦어 원본이 붙여넣어지는 문제 수정 ([1ee0278](https://github.com/acee90/snap-context/commit/1ee02785dc74bba2fa448994c98f205dfa6c6088))

## [0.3.0](https://github.com/acee90/snap-context/compare/v0.2.0...v0.3.0) (2026-12-17)


### Features

* customizable shortcuts, multi-capture copy and a simpler preview ([eb00f6c](https://github.com/acee90/snap-context/commit/eb00f6c58e5bd8c24304f0c3808db3e943bcc18a)), closes [#18](https://github.com/acee90/snap-context/issues/18)
* unify capture preview and annotation with a compact history grid ([e10fe53](https://github.com/acee90/snap-context/commit/e10fe53dd23848764c1b3f10be510bf65034984d)), closes [#11](https://github.com/acee90/snap-context/issues/11)

## [0.2.0](https://github.com/acee90/snap-context/compare/v0.1.0...v0.2.0) (2026-12-15)


### Features

* add zoomable previews with selectable OCR text and lossless capture overlays ([4600414](https://github.com/acee90/snap-context/commit/4600414e40591c5c36c64bb7133d4087543ea962))
* macOS 캡처와 운영체제별 저장 경로 및 최근 캡처 선택 개선 ([76fa45d](https://github.com/acee90/snap-context/commit/76fa45de0aa0e79d417d7072649bfc4b2898dee5))
* OS 네이티브 온디바이스 OCR 텍스트 복사 및 본문 검색 추가 ([ab74f58](https://github.com/acee90/snap-context/commit/ab74f58347190a4403bf4811c8ba1c332a5c1ef8))
* OS 네이티브 온디바이스 OCR 텍스트 복사 및 본문 검색 추가 ([6796bbd](https://github.com/acee90/snap-context/commit/6796bbd5331ade9db509c3d0e4b36966ef4df634)), closes [#5](https://github.com/acee90/snap-context/issues/5)
* show active keyboard shortcuts in the system tray menu ([d843813](https://github.com/acee90/snap-context/commit/d84381360fca1b94a2f55aea09202aa5bfb0e4a9))
* 여러 캡처의 주석을 개별 편집하고 사본을 일괄 저장해 첨부 ([e068999](https://github.com/acee90/snap-context/commit/e0689997232a33c31d555fd3c550b5ecf9afe70a)), closes [#7](https://github.com/acee90/snap-context/issues/7)
* 창 제목 스마트 정제 및 히스토리 인라인 이름 변경 추가 ([#13](https://github.com/acee90/snap-context/issues/13)) ([95e94a3](https://github.com/acee90/snap-context/commit/95e94a30d338fdd4d8b1c35ac9308e9a459b9e6e)), closes [#3](https://github.com/acee90/snap-context/issues/3)
* 초경량 빠른 주석 도구(토스트·미리보기 진입) 추가 ([#15](https://github.com/acee90/snap-context/issues/15)) ([2cb631e](https://github.com/acee90/snap-context/commit/2cb631e6f96cc8e9d7459861cf53326e08b6b5cf)), closes [#4](https://github.com/acee90/snap-context/issues/4)


### Bug Fixes

* show capture notifications on the primary monitor ([9ea7790](https://github.com/acee90/snap-context/commit/9ea7790436e4a95516f9ea9d1777927b083419c5)), closes [#7](https://github.com/acee90/snap-context/issues/7)

## 0.1.0 (2026-12-11)


### Features

* SnapContext 데스크톱 앱 첫 배포 ([48e5736](https://github.com/acee90/snap-context/commit/48e5736c68fe49e8a1c0495bf240525055c43dc7))


### Bug Fixes

* Tauri API를 Rust와 같은 버전 계열로 맞춤 ([235b227](https://github.com/acee90/snap-context/commit/235b227dd3c4d3d0cce59edb22921091012755c1))
