Feature: git-ux-mock.js parses and runs so Git UX mock mode renders
  As a user operating the app in Git UX mock mode,
  I want git-ux-mock.js to load without a SyntaxError,
  so that the Git workbench mock view renders instead of the whole script
  failing to parse and taking the mock mode down.

  # Source: defect found independently by the #229/#231/#233 acceptance agents.
  #         Card S-GITUX-MOCK-FIX-01 under Epic PRODUCT-SHELL-FIDELITY-20261024.
  #         Added 2026-12-18. New Backlog Story (no Done Story is edited).
  #
  # Current state (to be changed by this Story):
  # apps/sgenaxis-desktop/ui/git-ux-mock.js line 115 is the template literal
  # returned by changes(). It closes the OUTER template one backtick too early:
  # the fragment reads  ...</div></div>`}${state.live?...}  where the `} right
  # after </div></div> (the backtick at col 1640 + the brace at col 1641)
  # prematurely ends the outer template and leaves a stray '}'. The line then has
  # 7 backticks (odd) and { 20 vs } 21. node --check reports
  #   SyntaxError: Unexpected token '{'  at git-ux-mock.js:115
  # The file is a browser <script defer> IIFE (index.html:1420, no ESM), so the
  # browser ALSO fails to parse it: mock mode (isGitUxMockMode, app.js:4584) is
  # broken at runtime. The UI node --test suite slices individual functions via
  # node:vm and never loads the whole file, so 71/71 still pass and missed it.
  #
  # Intended behaviour: the  ${state.live? '<p ...>狀態來自 git_workbench_summary …</p>' : ''}
  # fragment belongs INSIDE the outer template, and the outer template closes only
  # at the final backtick before the ';'. The fix is to drop the stray `} so the
  # live-summary note is appended to the returned HTML when state.live is true.
  # (A minimal, behaviour-preserving fix; the dev-agent writes the fix and the test.)
  #
  # This Story does NOT change the mock's data or other behaviour; it only makes
  # the file a valid, loadable script again and pins the live-note branch so the
  # exact broken region can never silently regress.

  @S-GITUX-MOCK-FIX-1
  Scenario: the whole git-ux-mock.js compiles without a SyntaxError
    Given the full source of apps/sgenaxis-desktop/ui/git-ux-mock.js
    When the source is compiled as a script
    Then compilation succeeds with no SyntaxError

  @S-GITUX-MOCK-FIX-2
  Scenario: running the script registers the mock's public API
    Given a browser-like global object
    When git-ux-mock.js is executed against that global
    Then the global exposes EluSlotGitUxMock.boot as a function

  @S-GITUX-MOCK-FIX-3
  Scenario Outline: the changes view includes the live summary note only in live mode
    Given the mock is booted and its state.live is <live>
    When the changes view is rendered to HTML
    Then the HTML <contains> the text "狀態來自 git_workbench_summary"

    Examples: the fixed ${state.live ? … : ''} branch
      | case      | live  | contains      |
      | live on   | true  | contains      |
      | live off  | false | does not contain |
