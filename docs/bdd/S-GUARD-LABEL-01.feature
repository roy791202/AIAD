Feature: guard 依 PR 當下的標籤判斷
  作為 Owner，我想要加上標籤後 guard 就能正確認到，
  以便不必重跑或移除再加回標籤。

  # 規格：docs/product-plan/guard-stage2/01-design.md §3.5；背景：docs/LESSONS.md 2026-11-25（PR #119）

  @S-GUARD-LABEL-01-1
  Scenario: 讀取 PR 目前的標籤
    Given PR 目前有 spec-change 和 bug 標籤
    When 讀取標籤
    Then 得到這兩個標籤；PR 沒有標籤時得到空值且不算錯誤

  @S-GUARD-LABEL-01-2
  Scenario Outline: 讀不到標籤時不放行
    Given <情況>
    When 讀取標籤
    Then 讀取失敗，且不輸出任何標籤
    Examples:
      | 情況                   |
      | GitHub API 回報錯誤    |
      | PR 編號是空的          |
      | PR 編號不是數字        |
      | PR 編號夾帶路徑        |

  @S-GUARD-LABEL-01-3
  Scenario: 標籤名稱不能偽裝成另一個標籤
    Given PR 有一個名為 "bug,guard-change" 的標籤
    When 讀取標籤
    Then 讀取失敗，不會被當成 guard-change

  @S-GUARD-LABEL-01-4
  Scenario: CI 使用即時標籤，且只有讀取權限
    Given AI Dev Guard 的 workflow
    When 檢查設定
    Then 它不使用觸發事件附帶的標籤
    And token 只有讀取權限
