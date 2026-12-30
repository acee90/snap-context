---
name: "Captr 캡처 기록"
description: "날짜별 썸네일로 캡처를 찾아 복사하거나 여러 장을 함께 첨부하는 데스크톱 화면"
colors:
  ink: "#202b38"
  muted: "#536478"
  line: "#dbe2eb"
  accent: "#254f82"
  accent-hover: "#1c416e"
  paper: "#f7f9fc"
  surface: "#fff"
  toolbar: "#eaf0f7"
  selected: "#e6eef9"
  selection-edge: "#426fa5"
  warning-ink: "#815224"
  thumb-ground: "#e7edf4"
  shutter: "#d4333a"
  on-ink-focus: "#9cc3f0"
  snap: "#2b86ea"
typography:
  body:
    fontFamily: "Inter, Apple SD Gothic Neo, Malgun Gothic, Noto Sans CJK KR, system-ui, sans-serif"
    fontSize: "13px"
  headline:
    fontSize: "22px"
    fontWeight: 700
    lineHeight: 1.36
    letterSpacing: "-0.03em"
  day-title:
    fontSize: "12px"
    fontWeight: 680
    letterSpacing: "-0.02em"
  action:
    fontSize: "12px"
    fontWeight: 630
  filename:
    fontSize: "11px"
    fontWeight: 650
  metadata:
    fontSize: "11px"
  deletion-deadline:
    fontSize: "10px"
rounded:
  keycap: "4px"
  segment: "5px"
  icon: "6px"
  field: "7px"
  card: "8px"
  dialog: "12px"
spacing:
  tile-gap: "8px"
  gutter-compact: "12px"
  gutter: "16px"
components:
  capture-button:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.surface}"
    typography: "{typography.action}"
    rounded: "{rounded.field}"
    padding: "8px 12px"
  capture-button-hover:
    backgroundColor: "{colors.accent-hover}"
  capture-search:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.field}"
    padding: "0 8px 0 9px"
    height: "34px"
  thumbnail-size-control:
    backgroundColor: "{colors.toolbar}"
    rounded: "{rounded.field}"
    padding: "2px"
    height: "34px"
  thumbnail-size-control-pressed:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.accent}"
    rounded: "{rounded.segment}"
    padding: "0 6px"
    height: "28px"
  capture-card:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.card}"
  capture-card-selected:
    backgroundColor: "{colors.selected}"
    rounded: "{rounded.card}"
  history-footer:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.muted}"
    padding: "0 16px"
    height: "44px"
  history-footer-selected:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.accent}"
    height: "44px"
---

# Captr 캡처 기록 디자인 시스템

## Overview

**디자인 방향 · 캡처 갤러리**

밝은 청회색 바탕 위에 캡처를 날짜별로 배치한다. 썸네일로 화면을 알아보고, 파일명과 시각으로 원하는 캡처를 확인할 수 있도록 정보의 순서를 잡는다.

캡처 기록 창과 캡처 도구 막대는 같은 색상 토큰을 사용한다. 도구 막대는 화면 위에서 선택한 모드를 찾기 쉽도록 진한 파란색으로 표시한다.

- 화면 전체를 담는 16:10 썸네일
- 검색 옆에 놓인 세 단계 크기 조절
- 파란 윤곽선과 체크 표시로 드러나는 선택 상태

## Colors

진한 파란색 `accent`는 새 캡처, 그룹 선택, 선택 후속 작업에 쓴다. `selection-edge`는 선택 테두리, 드래그 선택 영역, 키보드 포커스의 윤곽에 쓰고, 연한 `selected`는 선택된 카드와 하단 바를 채운다.

`paper`는 창 바탕, `toolbar`는 제목 표시줄과 크기 조절 바탕, `surface`는 카드와 입력창, `thumb-ground`는 썸네일 바탕이다. `ink`는 제목과 파일명, `muted`는 앱, 시각, 보조 문구에 쓴다. 캡처 삭제 예약과 설정 경고는 `warning-ink`로 표시한다.

## Typography

Inter를 기본으로 사용하고 Apple SD Gothic Neo, Malgun Gothic, Noto Sans CJK KR을 한글 대체 글꼴로 둔다. 화면 제목은 22px, 날짜 제목은 12px, 파일명과 메타데이터는 11px이다. 파일명은 굵기로 구분하고 시각, 날짜별 개수, 선택 개수는 고정폭 숫자로 표시한다. 긴 파일명과 앱 이름은 한 줄에서 말줄임 처리한다.

## Layout

기록 창의 기본 크기는 464 × 568, 최소 크기는 360 × 400이다. 제목 표시줄은 40px, 하단 바는 44px이고 캡처 영역이 그 사이에서 스크롤된다. 검색과 썸네일 크기 조절은 헤더의 같은 줄에 둔다. 좌우 여백은 16px이며 창 너비가 390px 이하이면 12px이다.

기본 너비에서 `작게`, `보통`, `크게`는 각각 4열, 3열, 2열이다. 처음에는 `보통`이 열리고 변경한 크기는 다음에 창을 열 때도 적용된다. 그리드 간격은 8px이며 열 너비는 창 너비에 맞춰 늘어난다. 날짜 그룹은 가는 구분선 아래에 날짜, 개수, 그룹 선택 버튼을 한 줄로 배치한다.

## Elevation & Depth

카드는 면의 색과 1px 테두리로 구분한다. 선택된 카드에는 테두리와 같은 색의 1px 윤곽선을 더한다. 크기 조절의 활성 버튼은 `0 1px 2px #253f6324`, 삭제 예약 대화상자는 `0 12px 40px #13271a24` 그림자를 사용한다. 검색 포커스는 `0 0 0 2px`의 옅은 파란 링으로 표시한다.

## Shapes

카드는 8px 모서리 안에서 썸네일을 잘라내고, 이미지는 16:10 영역에 비율을 유지해 맞춘다. 검색, 새 캡처, 크기 조절의 바깥쪽 모서리는 7px이고 크기 조절 버튼은 5px이다. 선택 체크 버튼은 24 × 24px에 6px 모서리를 사용한다.

## Components

### 새 캡처

더하기 아이콘과 `새 캡처` 문구를 진한 파란 버튼으로 묶는다. 포인터를 올리면 파란색이 더 짙어지고, 캡처를 여는 동안에는 `여는 중`으로 표시하며 버튼을 비활성화한다.

### 검색과 크기 조절

검색창은 가용 너비를 채운다. 비어 있으면 `/` 키를 표시하고 입력 중에는 지우기 버튼을 표시한다. 크기 조절은 `작게`, `보통`, `크게` 중 하나를 눌린 상태로 표시한다. 눌린 버튼은 흰색 바탕과 파란 글자를 쓴다.

### 최근, 저장됨, 아카이브

검색 아래에 `최근`, `저장됨`, `아카이브` 필터와 장수를 두고, 그 아래에 고른 목록이 언제 정리되는지 한 문장으로 항상 표시한다. 눌린 버튼은 크기 조절과 같은 흰색 바탕과 파란 글자를 쓴다.

### 캡처 카드와 드래그 선택

썸네일이나 이름을 누르면 그 한 장만 선택하고, 모서리의 체크 버튼이나 Ctrl(⌘)+클릭으로 선택을 더하거나 뺀다. 창을 열면 가장 최신 캡처를 선택한다. 체크 버튼은 카드를 가리키거나 포커스가 안에 있을 때, 선택돼 있을 때, 호버를 지원하지 않는 환경에서 표시한다. 그리드의 빈 곳에서 끌면 반투명 파란 사각형과 교차하는 카드가 선택된다. 선택한 썸네일을 끌면 선택한 PNG를 함께 첨부할 수 있다.

삭제 예약 안내는 10px로 표시한다. 시계 아이콘과 `삭제 예약` 문구는 자리를 유지하고, 폭이 좁으면 뒤따르는 예약 시각을 말줄임 처리한다.

### 캡처 영역 확정

영역을 고르면 어두운 배경 위에 영역을 그대로 두고, 영역 오른쪽 아래에 `ink`색의 둥근 막대를 붙인다. 가운데에 캡처 셔터, 왼쪽에 취소, 오른쪽에 복사를 아이콘만으로 둔다. 셔터는 흰 테두리 안의 빨간 원(`shutter`)이고 지름 60px로 46px 막대의 위아래로 나온다. 글자가 없으므로 포인터를 올리거나 키보드 포커스가 오면 이름과 단축키를 바로 표시한다. 아래에 자리가 없으면 위로, 위에도 없으면 영역 안쪽으로 옮긴다. 전체 화면 모드에서는 모드 막대 바로 옆에 둔다. `복사`는 아무 파일도 남기지 않는다.

선택 영역의 테두리는 흰 선 아래에 `ink` 선을 깔아 흰 화면에서도 보이게 한다. 크기 표시는 영역 바깥 왼쪽 위에 두고, 위에 자리가 없으면 왼쪽 옆, 거기도 없으면 안쪽에 둔다.

### 캡처 직후 창

화면 오른쪽 아래에 방금 찍은 캡처 한 장을 `캡처하고 복사했어요` 문구와 함께 보여 주고, 7초 뒤 닫는다. 복사만 했을 때는 같은 자리에 `클립보드에 복사했어요`만 2초 동안 보여 준다. 포인터가 위에 있거나 끄는 동안에는 닫지 않는다. 이미지 아래에 `저장`, 편집, 삭제를 두고, 이미지를 끌면 첨부된다. 다음 캡처를 시작하면 닫고 새 캡처로 바꾼다.

이미지는 셔터가 열리듯 가운데에서 둥글게 0.38초 동안 펼쳐지고, 체크 표시는 쓰는 방향으로 그려진다. 새로 찍거나 복사했을 때만 움직이고, 편집을 마치고 돌아온 같은 캡처에는 되풀이하지 않는다. 움직임은 캡처와 복사를 늦추지 않으며, 움직임 줄이기 설정에서는 짧은 투명도 변화만 쓴다.

### 하단 바

일반 상태에서는 캡처 폴더와 선택 안내를 표시한다. 선택 상태에서는 같은 높이의 파란 바탕 위에 선택 개수와 현재 쓸 수 있는 작업을 표시한다. 한 장을 선택하면 복사 버튼을 보여주고, 여러 장을 선택하면 함께 끌어 첨부하는 방법을 안내한다.
