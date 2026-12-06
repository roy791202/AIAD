Feature: Keep a custom board path under the project root however the folder is written
  As an Owner who keeps a custom board file inside my project,
  I want the app to read that file even when the saved path writes the project folder differently,
  so that the app never silently shows another board and reports success.

  # Source: docs/product-plan/board-live-json/03-architecture.md §4 rule 3 ("path key")
  #         Review N-1 and N-2 of roy791202/AIAD#156 (PD-BOARD-LIVE-JSON-FIX-02)
  # Added 2026-12-05 (PD-BOARD-LIVE-JSON-PREPROD-06). S-BOARD-LIVE-JSON-02 is Done and was
  # accepted in #160, so this is a new Story. 02-4 (custom paths are kept) and 02-14 (the
  # app's own saved default of any project is switched) stay as they are; this Story only
  # says how rule 3 decides "this project's default" and "under the project root".
  #
  # Rule 3 compares the saved path and the project root folder by folder, the Windows way:
  # "\" and "/" are the same, case is ignored (non-ASCII letters too), and a "\\?\",
  # "\\?\UNC\" or "\\.\" prefix is ignored. "." parts and doubled separators in the project
  # root are ignored. The app only ever saved "<folder>/docs/board.json" without ".", ".."
  # or empty parts, so a saved path that has one was set by hand: it is a custom path and is
  # kept as it is. Nothing is looked up on disk to decide.
  # A saved path that ends with a separator ("...\docs\board.json\") is not the app's
  # default either: it is kept as it is, and the load reports that the file is missing
  # (03 §4 known limitations, review N-2 of #171).
  #
  # The cells are literal text, as in 02-17: "\" is one backslash character and "\\" is two
  # (the tests are Rust, not a Gherkin runner). <read> "the saved path" means the board is
  # read from <saved> exactly as written. In the other <read> values "\" and "/" are the same:
  # the host joins "docs/board.json" to the root as written.

  @S-BOARD-LIVE-JSON-03-1
  Scenario Outline: A saved full path is switched only when it is the app's own default, however it is written
    Given a project is bound at <root>
    And the saved board path is <saved>
    When the Owner loads the local board
    Then the board file read is <read>

    Examples: Custom paths under the project root are kept
      | case                              | root                  | saved                                             | read               |
      | non-ASCII case                    | "C:\w\Ä"              | "C:\w\ä\sub\docs\board.json"                      | the saved path     |
      | "\\?\" on the root only           | "\\?\C:\w\repo"       | "C:\w\repo\sub\docs\board.json"                   | the saved path     |
      | "\\?\" on the saved path only     | "C:\w\repo"           | "\\?\C:\w\repo\sub\docs\board.json"               | the saved path     |
      | "\\?\UNC\" on the saved path only | "\\srv\share\repo"    | "\\?\UNC\srv\share\repo\sub\docs\board.json"      | the saved path     |
      | "\\.\" on the saved path only     | "C:\w\repo"           | "\\.\C:\w\repo\sub\docs\board.json"               | the saved path     |
      | "." part in the root              | "C:\w\.\repo"         | "C:\w\repo\sub\docs\board.json"                   | the saved path     |
      | doubled separator in the root     | "C:\w\\repo"          | "C:\w\repo\sub\docs\board.json"                   | the saved path     |
      | doubled separator in the path     | "C:\w\repo"           | "C:\w\\repo\sub\docs\board.json"                  | the saved path     |
      | "." part in the path              | "C:\w\repo"           | "C:\w\repo\.\docs\board.json"                     | the saved path     |
      | ".." part in the path             | "C:\w\b"              | "C:\w\a\..\other\docs\board.json"                 | the saved path     |
      | the root is "/"                   | "/"                   | "/sub/docs/board.json"                            | the saved path     |
      | ASCII case                        | "D:\Work\Repo"        | "d:\work\repo\sub\docs\board.json"                | the saved path     |
      | trailing separator on the root    | "D:\work\repo\"       | "D:\work\repo\sub\docs\board.json"                | the saved path     |
      | "\" and "/" mixed                 | "D:/work/repo"        | "D:\work\repo/sub\docs/board.json"                | the saved path     |
      | the root is a drive root          | "C:\"                 | "C:\sub\docs\board.json"                          | the saved path     |

    Examples: The app's own saved default of this or another project is still switched
      | case                              | root                  | saved                                             | read                         |
      | another project                   | "C:\w\b"              | "C:\w\a\docs\board.json"                          | "C:\w\b\docs\board.json"     |
      | another project, "\\?\"           | "C:\w\b"              | "\\?\C:\w\a\docs\board.json"                      | "C:\w\b\docs\board.json"     |
      | sibling folder sharing a prefix   | "C:\w\repo"           | "C:\w\repo2\docs\board.json"                      | "C:\w\repo\docs\board.json"  |
      | another folder on the same share  | "\\srv\share\b"       | "\\srv\share\a\docs\board.json"                   | "\\srv\share\b\docs\board.json" |
      | this project, non-ASCII case      | "C:\w\Ä"              | "C:\w\ä\docs\board.json"                          | "C:\w\Ä\docs\board.json"     |
      | this project, the root is "/"     | "/"                   | "/docs/board.json"                                | "/docs/board.json"           |
      | this project, a drive root        | "C:\"                 | "C:\docs\board.json"                              | "C:\docs\board.json"         |
      | root ends with two separators     | "C:\w\repo\\"         | "C:\w\repo\docs\board.json"                       | "C:\w\repo\docs\board.json"  |