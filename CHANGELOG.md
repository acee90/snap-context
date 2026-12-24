# Changelog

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
