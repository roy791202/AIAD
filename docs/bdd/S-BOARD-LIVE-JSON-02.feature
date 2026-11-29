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

  @S-BOARD-LIVE-JSON-02-5
  Scenario: After a successful load the new path is saved
    Given the saved board path is "<project_root>/docs/PROJECT-BOARD.html"
    And the load request asks to persist the path
    When the Owner loads the local board
    Then the saved board path becomes "<project_root>/docs/board.json"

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
