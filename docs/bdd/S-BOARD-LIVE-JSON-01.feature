Feature: Load the desktop board from docs/board.json
  As the Owner using the desktop app,
  I want the app to load docs/board.json and show every card's id, title and light,
  and to tell me why when loading fails,
  so that I can follow project progress inside the app.

  # Source: docs/product-plan/board-live-json/01-requirements.md (F-1, F-4, F-5)
  #         docs/product-plan/board-live-json/02-ui-ux.md §3 (states S2–S6)
  # Owner decisions: Q1=A (board.json only), Q2=A (all items), Q4=A (no status column)

  Background:
    Given a project is bound in the desktop app
    And the board path resolves to "<project_root>/docs/board.json"

  @S-BOARD-LIVE-JSON-01-1
  Scenario: A valid board shows every item with its id, title and light
    Given docs/board.json has updatedAt "2026-11-29T10:00:00+08:00" and these items
      | id    | level | title        | light  |
      | E-1   | Epic  | Epic one     | Green  |
      | S-1   | Story | Story one    | Yellow |
      | T-1   | Task  | Task one     | Red    |
    When the Owner loads the local board
    Then the load status is "ok"
    And the board shows 3 cards: E-1 green, S-1 yellow, T-1 red
    And the message is "已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）"

  @S-BOARD-LIVE-JSON-01-2
  Scenario Outline: A card's light maps to a lamp zone, unknown values fall back to gray
    Given docs/board.json has one item "T-1" with light <light>
    When the Owner loads the local board
    Then card "T-1" is shown in the <zone> zone

    Examples:
      | light     | zone   |
      | "Gray"    | gray   |
      | "Blue"    | blue   |
      | "Yellow"  | yellow |
      | "Red"     | red    |
      | "Green"   | green  |
      | "green"   | green  |
      | "Purple"  | gray   |
      | ""        | gray   |
      | (missing) | gray   |

  @S-BOARD-LIVE-JSON-01-3
  Scenario: Cards without a usable id are skipped and cards without a title show "(untitled)"
    Given docs/board.json has these items
      | item                                 |
      | {"id": "T-1", "title": "Kept"}       |
      | {"id": "T-2"}                        |
      | {"id": "   ", "title": "Blank id"}   |
      | {"title": "No id"}                   |
      | "not an object"                      |
    When the Owner loads the local board
    Then the load status is "ok"
    And the board shows exactly cards "T-1" titled "Kept" and "T-2" titled "(untitled)"

  @S-BOARD-LIVE-JSON-01-4
  Scenario: A board with no items shows the empty state
    Given docs/board.json is {"version": 1, "items": []}
    When the Owner loads the local board
    Then the load status is "empty"
    And the message is "看板沒有卡片：<project_root>/docs/board.json"

  @S-BOARD-LIVE-JSON-01-5
  Scenario: A missing board file is reported as not found
    Given docs/board.json does not exist
    When the Owner loads the local board
    Then the load status is "error"
    And the message is "找不到看板檔案：<project_root>/docs/board.json"
    And the board shows no cards

  @S-BOARD-LIVE-JSON-01-6
  Scenario: Malformed JSON is reported with its line and column
    Given docs/board.json contains "{\n  \"items\": [\n    {\"id\": \"T-1\",\n  ]\n}"
    When the Owner loads the local board
    Then the load status is "error"
    And the message starts with "看板檔案不是有效的 JSON（第 4 行第 3 欄）"
    And the message ends with "<project_root>/docs/board.json"
    And the board shows no cards

  @S-BOARD-LIVE-JSON-01-7
  Scenario Outline: Valid JSON that is not the board.json format is reported as a format mismatch
    Given docs/board.json contains <content>
    When the Owner loads the local board
    Then the load status is "error"
    And the message is "看板檔案格式不符（需要 docs/board.json 格式，缺少 items）：<project_root>/docs/board.json"
    And the board shows no cards

    Examples:
      | case                     | content                                        |
      | no items key             | {"version": 1}                                 |
      | items is not an array    | {"items": {"id": "T-1"}}                       |
      | top level is an array    | [{"id": "T-1"}]                                |
      | old snapshot format      | {"asOf": "2026-11-01", "tasks": [{"id": "T-1"}]} |
      | old HTML board           | <html><script id="board-snapshot">{}</script>  |

  @S-BOARD-LIVE-JSON-01-8
  Scenario: The version field is accepted as a number or a string
    Given docs/board.json has version <version> and one item "T-1"
    When the Owner loads the local board
    Then the load status is "ok"

    Examples:
      | version |
      | 1       |
      | "1"     |
      | null    |

  @S-BOARD-LIVE-JSON-01-9
  Scenario: Loading never writes to the board file
    Given docs/board.json is a valid board
    When the Owner loads the local board
    Then the result reports write_back false
    And the bytes of docs/board.json are unchanged

  @S-BOARD-LIVE-JSON-01-10
  Scenario: Card text is kept as data and never interpreted
    Given docs/board.json has one item "T-1" titled "<img src=x onerror=alert(1)> & \"quotes\""
    When the Owner loads the local board
    Then card "T-1" has exactly that title text
    And the board panel shows the title as text, not as markup

  @S-BOARD-LIVE-JSON-01-11
  Scenario: The real repository board loads within one second
    Given the repository's own docs/board.json (about 1.8 MB, about 380 items)
    When the board is loaded through the host on a local disk
    Then the load status is "ok"
    And every item with a non-blank id is shown
    And loading takes less than 1 second

  @S-BOARD-LIVE-JSON-01-12
  Scenario: Git board sync works with a board.json file
    Given a git board sync fixture whose board file is docs/board.json
    When a sync runs that does not touch the board file
    Then the sync reads the board through the same loader
    And no board write is detected
