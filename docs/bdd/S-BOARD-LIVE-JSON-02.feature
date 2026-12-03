Feature: Default the board path to docs/board.json and switch old saved paths
  As an Owner who used the old board,
  I want the app to read docs/board.json by default and replace my old saved path automatically,
  so that the board works after upgrading without editing settings.

  # Source: docs/product-plan/board-live-json/01-requirements.md (F-2, F-3, F-5)
  #         docs/product-plan/board-live-json/02-ui-ux.md §4
  #         docs/product-plan/board-live-json/03-architecture.md §4 (effective_board_path)
  # Owner decision: Q3=A (switch only the exact old default; keep custom paths)

  Background:
    Given a project is bound at "<project_root>"
    And "<project_root>/docs/board.json" is a valid board with one item "T-1"

  @S-BOARD-LIVE-JSON-02-1
  Scenario: With no saved path the app reads docs/board.json
    Given the saved board path is empty
    And the load request gives no path
    When the Owner loads the local board
    Then the board file read is "<project_root>/docs/board.json"
    And the load status is "ok"

  @S-BOARD-LIVE-JSON-02-2
  Scenario Outline: An old default saved path is switched to docs/board.json
    Given the saved board path is <saved>
    When the Owner loads the local board
    Then the board file read is "<project_root>/docs/board.json"
    And the load status is "ok"

    Examples:
      | saved                                      |
      | "docs/PROJECT-BOARD.html"                  |
      | "  docs/PROJECT-BOARD.html  "              |
      | "docs\PROJECT-BOARD.html"                  |
      | "DOCS/project-board.HTML"                  |
      | "<project_root>/docs/PROJECT-BOARD.html"   |
      | "<project_root>\docs\PROJECT-BOARD.html"   |

  @S-BOARD-LIVE-JSON-02-3
  Scenario: An old default path sent with the load request is switched too
    Given the saved board path is empty
    And the load request gives path "docs/PROJECT-BOARD.html"
    When the Owner loads the local board
    Then the board file read is "<project_root>/docs/board.json"

  # 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-04): a full path ending in "/docs/board.json"
  # is the app's own saved default, not a custom path; see 02-14.
  @S-BOARD-LIVE-JSON-02-4
  Scenario Outline: A custom saved path is kept as it is
    Given the saved board path is <saved>
    When the Owner loads the local board
    Then the board file read is <read>

    Examples:
      | saved                                  | read                                   |
      | "boards/team.json"                     | "<project_root>/boards/team.json"      |
      | "docs/PROJECT-BOARD.json"              | "<project_root>/docs/PROJECT-BOARD.json" |
      | "other/docs/PROJECT-BOARD.html"        | "<project_root>/other/docs/PROJECT-BOARD.html" |
      | "<other_root>/docs/PROJECT-BOARD.html" | "<other_root>/docs/PROJECT-BOARD.html" |

  # Reworded 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-04, review B-1 of BOOT-01): this
  # scenario only says where the saved path points. How it is written is 02-16.
  @S-BOARD-LIVE-JSON-02-5
  Scenario: After a successful load the new path is saved
    Given the saved board path is "<project_root>/docs/PROJECT-BOARD.html"
    And the load request asks to persist the path
    When the Owner loads the local board
    Then the saved board path points to "<project_root>/docs/board.json"

  @S-BOARD-LIVE-JSON-02-6
  Scenario: A failed load does not change the saved path
    Given the saved board path is "boards/missing.json"
    And the load request asks to persist the path
    When the Owner loads the local board
    Then the load status is "error"
    And the saved board path is still "boards/missing.json"

  @S-BOARD-LIVE-JSON-02-7
  Scenario Outline: A network address is still rejected as a board path
    Given the Owner tries to save the board path <path>
    Then the settings are rejected with a local-file-path error

    Examples:
      | path                       |
      | "http://127.0.0.1:8788/"   |
      | "https://example.com/b.json" |

  @S-BOARD-LIVE-JSON-02-8
  Scenario: The app's built-in defaults no longer name PROJECT-BOARD.html
    Given the desktop UI, the host settings and the IPC command defaults
    When their default board path is read
    Then every default is "docs/board.json"

  @S-BOARD-LIVE-JSON-02-9
  Scenario: The verification tools prepare a board.json fixture
    Given a clean fixture directory for sgenaxis-verify-default
    When tools/verify/seed_default_data.py runs
    Then the fixture contains a board.json in the board.json format
    And the portable harness mock bridge reports board_path "docs/board.json"

  # Added 2026-12-01 (PD-BOARD-LIVE-JSON-PREPROD-02, card PD-BOARD-LIVE-JSON-BOOT-01).
  # The app loads the board by itself at startup and when a project is bound.
  # PR #136 verification found that this startup path did not save the switched path
  # and did not show the host message, so 02-1/02-5 did not hold in the real app.
  # "The status bar" is the always-visible bottom bar; "#board-live-status" is hidden
  # by design, so the status bar is where the Owner can read the host message.

  # On project bind the app may open the project scene afterwards and put the scene
  # message in the status bar; that later text is outside 02-10 (review N-2, 2026-12-01).
  @S-BOARD-LIVE-JSON-02-10
  Scenario Outline: Loading the board at <moment> shows the host's result message
    Given the saved board path is empty
    And "<project_root>/docs/board.json" is a valid board with <cards>
    When the app loads the board at <moment>
    Then the board load status text is the host message <message>
    And right after the load finishes the status bar shows the host message <message>
    And a toast says <toast>

    Examples:
      | moment                 | cards      | message                                            | toast            |
      | startup                | one item   | "已載入 1 張卡（資料時間 <updatedAt>）"            | "已載入本機看板投影" |
      | startup                | no items   | "看板沒有卡片：<project_root>/docs/board.json"     | "本機看板為空"     |
      | project bind           | one item   | "已載入 1 張卡（資料時間 <updatedAt>）"            | "已載入本機看板投影" |

  @S-BOARD-LIVE-JSON-02-11
  Scenario: A failed load at startup shows the host's error message
    Given the saved board path is "docs/missing.json"
    When the app loads the board at startup
    Then the board shows no cards
    And a toast says "找不到看板檔案：<project_root>/docs/missing.json"
    And the board load status text is that same message
    And the status bar shows that same message
    And no toast says "已載入本機看板投影"

  # Reworded 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-04, review B-1 of BOOT-01).
  # The first version said the saved path "is <project_root>/docs/board.json", a full path.
  # A full path does not follow the bound project (see 02-14). This scenario now only says
  # where the saved path points; how it is written is 02-16.
  @S-BOARD-LIVE-JSON-02-12
  Scenario: Loading the board at startup saves the switched path
    Given the saved board path is "<project_root>\docs\PROJECT-BOARD.html"
    When the app loads the board at startup
    Then the board shows the cards from "<project_root>/docs/board.json"
    And after the app is closed the saved board path points to "<project_root>/docs/board.json"

  # Added 2026-12-01 (PD-BOARD-LIVE-JSON-PREPROD-03, high-tier review B-1 of PREPROD-02).
  # With BOOT-01 every startup asks to persist the path. A settings file that cannot be
  # written (locked, read-only, disk full) must not hide a board that was read fine.
  # The warning rides on the host message, so every place that shows the message shows it.

  @S-BOARD-LIVE-JSON-02-13
  Scenario Outline: The board is still returned when the switched path cannot be saved
    Given the saved board path is "<project_root>/docs/PROJECT-BOARD.html"
    And "<project_root>/docs/board.json" is a valid board with <cards>
    And the host settings file cannot be written
    And the load request asks to persist the path
    When the Owner loads the local board
    Then the load status is "<status>"
    And the board shows <cards>
    And the message starts with <message> followed by "；看板路徑沒有存回設定："
    And after that the message includes the reason the settings file could not be written

    Examples:
      | cards       | status | message                                         |
      | three items | ok     | "已載入 3 張卡（資料時間 <updatedAt>）"         |
      | no items    | empty  | "看板沒有卡片：<project_root>/docs/board.json"  |

  # Added 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-04, review B-1 of BOOT-01, merged in #144).
  # Project A is bound, the app is restarted, and OPEN switches to project B. The path box
  # and the settings may still hold the full path that #144 saved for A. A full path that
  # ends in "/docs/board.json" is the app's own saved default, so it means "this project's
  # docs/board.json" (03 §4 rule 3). "<root_a>" and "<root_b>" are both real folders.
  @S-BOARD-LIVE-JSON-02-14
  Scenario Outline: After a restart, switching to another project loads that project's board
    Given project A at "<root_a>" was bound and the app was restarted
    And "<root_a>/docs/board.json" is a valid board with five items
    And "<root_b>/docs/board.json" is a valid board with two items
    And the saved board path is <saved>
    When the Owner opens project B at "<root_b>"
    Then the board shows the two items from "<root_b>/docs/board.json"
    And the load status is "ok"
    And the message is "已載入 2 張卡（資料時間 <updatedAt>）"
    And after the app is closed the saved board path is "docs/board.json"

    Examples:
      | saved                          |
      | "docs/board.json"              |
      | "<root_a>/docs/board.json"     |
      | "<root_a>\docs\board.json"     |

  # Added 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-04, review N-2 of BOOT-01).
  # Every startup asks to persist the path. When the value to save is the saved value,
  # the settings file is not written, so a locked settings file gives no 02-13 warning.
  @S-BOARD-LIVE-JSON-02-15
  Scenario Outline: The settings file is not rewritten when the saved path does not change
    Given the saved board path is <saved>
    And "<project_root>/docs/board.json" is a valid board with three items
    And the host settings file cannot be written
    And the load request asks to persist the path
    When the Owner loads the local board
    Then the load status is "ok"
    And the message is "已載入 3 張卡（資料時間 <updatedAt>）" with no warning after it
    And the saved board path is still <saved>

    Examples:
      | saved               |
      | "docs/board.json"   |
      | "docs\board.json"   |

  # Added 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-04, review B-1 of BOOT-01).
  # #144 saved "<project_root>/docs/board.json", a full path that does not follow the bound
  # project. A board under the project root is saved relative to it, with "/"; only a
  # custom board outside the root keeps its full path.
  @S-BOARD-LIVE-JSON-02-16
  Scenario Outline: The saved board path is relative to the project root
    Given the saved board path is <saved>
    And <board> is a valid board
    And the load request gives path <request> and asks to persist the path
    When the Owner loads the local board
    Then the load status is "ok"
    And the saved board path becomes <after>

    Examples:
      | saved                                     | request                                   | board                             | after                             |
      | ""                                        | none                                      | "<project_root>/docs/board.json"  | "docs/board.json"                 |
      | "<project_root>\docs\PROJECT-BOARD.html"  | none                                      | "<project_root>/docs/board.json"  | "docs/board.json"                 |
      | ""                                        | "<project_root>/docs/PROJECT-BOARD.html"  | "<project_root>/docs/board.json"  | "docs/board.json"                 |
      | "<project_root>/docs/board.json"          | none                                      | "<project_root>/docs/board.json"  | "docs/board.json"                 |
      | "<project_root>/boards/team.json"         | none                                      | "<project_root>/boards/team.json" | "boards/team.json"                |
      | ""                                        | "<other_root>/boards/team.json"           | "<other_root>/boards/team.json"   | "<other_root>/boards/team.json"   |

  # Added 2026-12-03 (PD-BOARD-LIVE-JSON-PREPROD-05, review N-1 of #152 / FIX-01).
  # 02-16 checks "under the root" by string prefix only, so "<project_root>/../other/board.json"
  # was saved as "../other/board.json" and, after a project switch, pointed at a folder next
  # to the new project. A path with a ".." segment after the root may leave the root, so it
  # is saved in full and keeps pointing at the same file. Names that only contain dots
  # ("..data", "a..b.json") are not ".." segments and stay relative.
  # Revised the same day (review B-2 of #154): a separator right after the root (an empty
  # first segment, e.g. "<project_root>\\docs\board.json") is also saved in full. Saved as
  # "/docs/board.json" it would be joined to the drive root on Windows, or be a full path
  # elsewhere, and read a file outside the root. An empty segment in the middle
  # ("docs//board.json") points at the same file and stays relative.
  # In <after>, "\" and "/" are treated as the same (review N-1 of #154): the value saved is
  # the full path as the host resolved it, e.g. "D:\work\repo\../other/board.json" on Windows
  # for the first two rows.
  @S-BOARD-LIVE-JSON-02-17
  Scenario Outline: A board path that may leave the project root is saved in full
    Given the saved board path is <saved>
    And <board> is a valid board
    And the load request gives path <request> and asks to persist the path
    When the Owner loads the local board
    Then the load status is "ok"
    And the saved board path becomes <after>

    Examples:
      | saved                  | request                                | board                                  | after                                  |
      | ""                     | "../other/board.json"                  | "<project_root>/../other/board.json"   | "<project_root>/../other/board.json"   |
      | "../other/board.json"  | none                                   | "<project_root>/../other/board.json"   | "<project_root>/../other/board.json"   |
      | ""                     | "<project_root>/../other/board.json"   | "<project_root>/../other/board.json"   | "<project_root>/../other/board.json"   |
      | ""                     | "<project_root>\..\other\board.json"   | "<project_root>\..\other\board.json"   | "<project_root>\..\other\board.json"   |
      | ""                     | "<project_root>\\docs\board.json"      | "<project_root>\\docs\board.json"      | "<project_root>\\docs\board.json"      |
      | ""                     | "<project_root>//docs/board.json"      | "<project_root>//docs/board.json"      | "<project_root>//docs/board.json"      |
      | ""                     | "<project_root>/..data/board.json"     | "<project_root>/..data/board.json"     | "..data/board.json"                    |
