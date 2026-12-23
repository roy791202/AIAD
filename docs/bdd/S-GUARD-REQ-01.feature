Feature: guard 成為合併到 main 的必要檢查
  作為 Owner，我想要 guard 紅燈時不能合併，
  以便流程規則由 GitHub 強制，而不是靠自律。

  # 規格：docs/product-plan/guard-stage2/01-design.md §3.6

  @S-GUARD-REQ-01-1
  Scenario: 版本化的規則包含 guard 並保留階段 1 的保護
    Given docs/ci/main-ruleset.stage2.json
    When 與階段 1 的規則比對
    Then 必要檢查是 guard、tests、lint + test subset、rust-windows
    And 其他保護不變，略過名單是空的

  @S-GUARD-REQ-01-2 @manual
  Scenario: 套用後紅燈被擋、綠燈放行
    Given Owner 已把規則更新到 GitHub
    When 以只讀方式查看 PR 的合併狀態
    Then guard 紅燈的 PR 不可合併
    And 四項檢查全綠且沒有衝突的 PR 可以合併
