Feature: 規劃 PR 可以修訂尚未開工的卡片
  作為規劃者，我想要在開工前修正卡片內容或記錄決策，
  以便規格改變時不必繞過 guard。

  # 規格：docs/product-plan/guard-stage2/01-design.md §3.4

  @S-GUARD-PLAN-02-1
  Scenario Outline: 修訂 Backlog 或 Todo 的卡片通過
    Given base 看板上有一張未開工的卡片
    When 規劃 PR <修訂> 且 guard 執行
    Then guard 通過
    Examples:
      | 修訂                                       |
      | 修改標題、情境並追加備註                   |
      | 記錄決策，把紅燈改成灰燈並移到 Todo        |

  @S-GUARD-PLAN-02-2
  Scenario Outline: 修訂不可宣稱進度、核准或改寫紀錄
    Given base 看板上有一張未開工的卡片
    When 規劃 PR <違規修訂> 且 guard 執行
    Then guard 失敗，並指出卡片 ID 與違規欄位
    Examples:
      | 違規修訂                   |
      | 移到 In Progress           |
      | 改成綠燈                   |
      | 把 tdd 改成 Green          |
      | 把 ci 改成 Green           |
      | 加上 approvedBy            |
      | 把 BDD 情境改成 Green      |
      | 改變 level                 |
      | 改變 createdAt             |
      | 刪除舊備註                 |
      | 改寫舊 history             |
