# AIAD P3.0 Delegated Authority — UI/UX（預製期步驟 2）

> **層級：[L2 介面]**（本步只談「有沒有介面、介面是什麼、各狀態怎麼呈現」；不含架構 L1 與實作 L3）。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；後續各題的決定見 [09](09-open-decisions.md)，只剩 OQ-4 的誤擋上限數值待填。
> 承接 [P3 步驟 1 需求草稿]；延續 P2 的 `02-ui-ux`（headless 判斷）。

## 1. 原則：P3 仍是 headless 引擎；真實能力新增「運維面」需求，但不等於做 GUI

- P3 和 P2 一樣是**背景核心引擎**，服務流程治理，不是終端使用者功能 → **預設不做 GUI**。
- P3 相對 P2 的**唯一新增 UX 需求**是「運維面」：真實能力有真實後果，運維者需要能 **(a) 看引擎做了什麼**（稽核）、**(b) 開關能力與放量**（旗標）、**(c) 看健康**（指標）。
- 但這些需求用**既有、使用者已熟悉的面**滿足即可，**不自建儀表板/GUI**（避免過度設計，符合專案「非必要不做」）。

## 2. 參考產品對照表（借用慣例，不照抄 UI）

| 參考產品 | 借用的慣例 | 在 P3 怎麼體現 |
|---|---|---|
| Open Policy Agent（OPA）decision logs | 政策即設定、每次決策輸出可稽核的 decision log | 決策寫 append-only 稽核（延續 P2），不做查詢 UI |
| HashiCorp Vault audit device | append-only 稽核、祕密永不出現在 log | 稽核 JSONL 僅記雜湊/結果，token 不落地（INV-P3-7） |
| GitHub branch protection／merge queue | 平台保護為權威、合併受規則閘門、設定即 YAML/UI 設定 | 真實平台保護為唯一權威；能力開關走設定檔旗標 |
| 雲 IAM（AWS/GCP）console | 權限/授權以設定與稽核呈現，而非自訂互動 | grant/policy 以設定與稽核呈現，不做互動授權 UI |
| （本專案）board.html／ALERT Monitor | 既有的唯讀觀察面 | 若需「看板化」觀察，**複用**既有看板/monitor，不新建 |

## 3. 「介面」的實體（P3 不做畫面，介面＝這四樣）

- **操作面＝設定/旗標檔**：真實合併的開關、白名單與保護清單。檔案目前不存在；位置與格式是 `crates/authority/settings/` 的單一 JSON（D-P3-7，Owner 已決（2026-12-25），見 [09 §4](09-open-decisions.md)），原寫的 `pr_merge_policy.yaml`、`authority_registry.yaml` 是 P2 基線的名稱，crate 不能讀 YAML。`autonomous_enabled` 維持 off；開關能力＝改設定＋過關卡，不是點按鈕。
- **觀察面＝append-only 稽核**（JSONL）：每次決策/執行一筆完整事件（無祕密）；人／既有工具可讀。
- **操作程序＝運維 runbook（文件）**：開啟/關閉能力、放量階梯、回滾（反序關旗標→git revert）、事故處置；內容見 P3 的 [08](08-release-plan.md)。
- **健康面＝稽核衍生指標**：誤報率、降級率、0 未授權副作用判準、放量 %（階梯 OQ-4 已決＝test→canary→5/50/100%；**具體數值由 Owner 在進正式 repo 前填，D-P3-11**）；不自建儀表板，數據源自稽核。

## 4. 各狀態呈現（對觀察/運維面，非畫面）

- **空（empty）**：registry 空／無事件 → 稽核為空；預設 default-deny，不誤判為「已授權」。
- **載入/進行（loading）**：真實 API 往返期間 → 狀態為 WAIT；不先寫副作用、不先報成功。
- **錯誤（error）**：DENIED/BLOCKED → 稽核記原因（受保護路徑、平台拒絕、憑證/指紋不符…），無祕密。
- **降級（degraded）**：真實 GitHub 不可用/逾時 → 永不 ALLOWED；稽核與健康面可見降級；有逾時；**合併寫入不自動重試**（回應遺失／不明一律走 RECONCILE，見 INV-P3-13）。
- **不明（reconcile）**：送出後回應不明 → RECONCILE；以真實 PR 狀態為權威，稽核記對帳結果。

## 5. 過度設計檢查（逐項確認沒超出需求）

- ❌ 不做授權/合併的互動 GUI（需求沒有；平台保護與設定檔已足）。
- ❌ 不自建健康儀表板（若要視覺化，複用 board.html 或 ALERT Monitor）。
- ❌ 不做 grant 管理介面（grant 走真實簽發來源＋設定/稽核）。
- ✅ 只保留「設定檔＋稽核＋runbook＋（衍生）健康指標」——都是運維已熟悉、需求支撐的最小面。

## 6. 待決（D-UI，給 Owner）

- **D-P3-UI-1**：是否要一支**唯讀 CLI／audit viewer**（純讀稽核、印最近決策/健康）？**建議預設否、延後**；真有運維痛點再加，且只做唯讀、不做任何授權/合併操作入口。（與 P3-OQ-4 健康指標呈現相關。）
- **D-P3-UI-2**：健康面若要視覺化，複用既有 board.html／ALERT Monitor，或先純稽核＋runbook？**建議先純稽核＋runbook**。

## 7. 本步交付與下一步

- **交付**：本 UI/UX 判斷——**P3 維持 headless**，介面＝設定檔＋append-only 稽核＋運維 runbook＋衍生健康指標；不自建 GUI/儀表板；D-UI 皆建議延後。
- **下一步**：核准後進**步驟 3（架構骨架）**——把 P3-A/B/C/E 的真實 adapter 對應到 P2 凍結 ports、畫依賴圖與每個真實 use case 的跨層資料流（L1）。
