Feature: 規劃 PR 可以新增文件與未開工的卡片
  作為規劃者，我想要讓預製期文件和新卡片不必對應送審中的 Task 就能通過 guard，
  以便卡片先進看板，後續的程式 PR 才對得到卡。

  # 規格：docs/product-plan/guard-stage2/01-design.md §3.3、§3.4

  @S-GUARD-PLAN-01-1
  Scenario: 只改規劃文件的 PR 通過
    Given PR 只改了 docs/ 下允許的文件，沒有對應卡片
    When guard 執行
    Then guard 通過，並顯示這是規劃 PR

  @S-GUARD-PLAN-01-2
  Scenario Outline: 新增未開工的卡片通過
    Given PR 新增一張 <卡片>
    When guard 執行
    Then guard 通過
    Examples:
      | 卡片                                       |
      | Backlog 灰燈的 Task                        |
      | Todo 灰燈的 Task                           |
      | tdd 為 Red 的 Backlog Task                 |
      | Backlog 灰燈的 Story                       |
      | Backlog 灰燈的 Epic                        |
      | 紅燈且原因以「待決策：」開頭的 Backlog Task |

  @S-GUARD-PLAN-01-3
  Scenario Outline: 新卡不可宣稱已有進度或已核准
    Given PR 新增一張 <違規內容> 的卡片
    When guard 執行
    Then guard 失敗，並指出卡片 ID 與違規欄位
    Examples:
      | 違規內容                 |
      | status 為 In Progress    |
      | 綠燈                     |
      | 紅燈但不是待決策         |
      | tdd 為 Green             |
      | BDD 情境為 Green         |
      | ci 為 Green              |
      | 已填 approvedBy          |
      | 已填 prUrl               |
      | 已填 startedAt           |
      | 已填 completedAt         |

  @S-GUARD-PLAN-01-4
  Scenario Outline: 含有規劃文件以外的變更就不是規劃 PR
    Given 沒有對應卡片的 PR 除了規劃文件，還 <其他變更>
    When guard 執行
    Then guard 失敗，並指出沒有對應的 Task 卡片
    Examples:
      | 其他變更                       |
      | 改了產品程式                   |
      | 改了 .agents/skills/ 的規則    |
      | 在 docs/ 下新增可執行腳本      |
      | 改了 README.md                 |
      | 把產品檔案搬進 docs/           |

  @S-GUARD-PLAN-01-5
  Scenario: 新增 BDD 情境仍需要核准標籤
    Given 規劃 PR 新增了 .feature 檔
    When guard 執行
    Then 沒有 spec-change 標籤時失敗，有標籤時通過

  @S-GUARD-PLAN-01-6
  Scenario: 規劃中的佈署卡不要求 CHANGELOG
    Given 規劃 PR 新增一張佈署卡
    When guard 執行
    Then 佈署卡為 Planned 時通過，且不要求更新 CHANGELOG
    And 佈署卡已開始佈署時失敗，並要求更新 CHANGELOG

  @S-GUARD-PLAN-01-7
  Scenario Outline: 規劃 PR 不可動到既有進度
    Given 規劃 PR <變更>
    When guard 執行
    Then guard 失敗，並指出被動到的卡片或欄位
    Examples:
      | 變更                                 |
      | 修改 In Progress 的卡片              |
      | 修改 In Review 的卡片                |
      | 修改 Done 的卡片                     |
      | 刪除卡片                             |
      | 刪除卡片並新增只差大小寫的 ID        |
      | 修改 updatedAt 以外的看板最上層欄位  |

  @S-GUARD-PLAN-01-8
  Scenario Outline: 無法判斷或沒有實質變更時不放行
    Given 沒有對應卡片的 PR，且 <情況>
    When guard 執行
    Then guard 失敗
    Examples:
      | 情況                               |
      | 只改了看板最上層的 updatedAt       |
      | 沒有提供 base commit               |
      | base commit 不存在                 |

  @S-GUARD-PLAN-01-9
  Scenario: 標題可以寫出正在規劃的卡片 ID，但不能藉此夾帶程式
    Given PR 標題含有本 PR 新增的 Backlog 卡片 ID
    When guard 執行
    Then 只有規劃內容時通過
    And 含有產品程式時失敗，並指出卡片必須是 In Review
