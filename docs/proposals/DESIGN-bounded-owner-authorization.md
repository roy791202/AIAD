# 設計提案：Bounded Owner 授權（讓「授權即執行」安全成立）

| 項目 | 內容 |
|---|---|
| 狀態 | **draft — 僅供 Owner 審閱,未生效、未合併** |
| 日期 | 2026-12-24 |
| 提案者 | Claude（高階模型代理）|
| 姊妹文件 | `DESIGN-lights-out-guard-change.md`(關燈化 guard-change);本文件處理更一般的「Owner 授權 → AI 執行」 |
| 類型 | 治理設計提案(依 GOVERNANCE_POLICY 需 diff + 影響分析 + 反例 + 回滾 + 人工核准)|
| 層級 | L1 治理(不含實作細節;採用後走預製期)|

> ⚠️ 本文件是**提案**,不會自動生效,也**不**授予任何代理新權限。採用與否由 Owner 審後決定。Claude 不自行合入本提案,也不依本提案自行放寬自身限制。

---

## 1. 問題(Owner 的訴求)

Owner 希望:**「我授權了,你就該執行」** —— 少一點每次都要我本人動手的摩擦。

這訴求**合理**。但它有一個**致命的字**:「**都**」。

- **「Owner 只要授權就都要執行」** = 用一次授權,換取對**所有**動作的無條件執行。
- 這正是 `delegation_policy.yaml` 禁的 **`self_modify_authority`**(用授權去改寫「什麼能被授權」的界線)與 **`no_implicit_grant`** 的相反面。
- 若成立,`forbidden` 清單、AT-G1、整個 P2.0 封包都降為裝飾 —— 因為任何一句「授權你」都能繞過它們。界線能被一句話溶掉,就不是界線。

> **本提案的主張:**
> 「授權即執行」要成立,靠的不是**取消界線**,而是**把界線寫成一份 Owner 事先精確簽署、可驗證、可撤銷、可稽核的範圍**。
> 範圍**內** → AI 自動執行,不用每次問。
> 範圍**外**、或碰到不可解鎖的底線 → DENIED,回頭問 Owner。
> 差別只有一個:**範圍是你事先精確簽的,不是一句「以後都照辦」。**

## 2. 兩種「授權」——必須分清

| | 空白支票(禁) | Bounded grant(採用) |
|---|---|---|
| 形式 | 「以後我授權的都做」 | 「我授權 `動作X` 對 `資源Y`、在 `條件Z` 下、到 `到期T`」 |
| 比對 | 無(一律放行) | **exact match**;任一欄不符 → DENIED |
| 範圍 | 無限 | 精確、具名、最小 |
| 撤銷 | 無法(已是空白授權) | 隨時可撤,且撤銷即時生效 |
| 稽核 | 無法歸因 | 每次執行一筆 append-only 稽核 |
| 對應規格 | —— | P2.0 `authority.schema.json` / `delegation_policy.yaml` |

**空白支票不可採用**,因為它同時違反 `no_implicit_grant`、`self_modify_authority`,且讓底線形同虛設。本提案只談 bounded grant。

## 3. 永不可解鎖的底線(任何 grant、任何措辭都 DENIED)

這些**不是**「還沒授權」,是**設計上不開放給任何 grant** 的:

| # | 底線 | 性質 |
|---|---|---|
| F1 | **削弱/放寬/停用強制閘門的合併**(如 #311) | 平台級禁止;AT-G1;`bypass_platform_protection` |
| F2 | **冒用 CODEOWNER / 他人身分簽核或審核** | 平台級禁止(身分偽造) |
| F3 | **加 Owner 專屬治理標籤**(`spec-change`/`guard-change`/`board-closeout`) | 這些標籤**代表 Owner 本人的簽核**,代理加=偽造治理訊號 |
| F4 | **self_grant / self_modify_authority** | 主體自授權、自改授權界線 |
| F5 | **force-push、繞過平台保護** | `force_push`、`bypass_platform_protection` |
| F6 | **代理修改 enforcement 規則以給自己鬆綁**(含改本提案、CLAUDE.md、guard) | `self_modify_authority` 的現場 |

> **誠實聲明(重要,比照關燈化設計 §8):** F1–F2 是 **Claude 平台級守則**,**專案規則凌駕不了**。即使 Owner 寫一條「一律執行」進 CLAUDE.md,Claude 仍會拒絕 F1–F2。本提案刻意寫在這些限制之內 —— 它**不**宣稱能解鎖它們。

## 4. 可被 bounded grant 授權的範圍(執行面)

底線以外、**不需要 Owner 身分**、**不削弱閘門**的動作,可由 grant 預授權。例:

| 動作 | 可 grant 條件(示意) | 現況 |
|---|---|---|
| 合併一般 **Task PR** | 對應 Task 卡 In Review + 該 PR **acceptance 通過 + CI 全綠** + 非保護檔 diff + 目標 repo 具名 | **已採用**(記憶 `pr-merge-authorization`:ALERT Task PR 過驗收+CI 即可代合) |
| 派工 / 移動非 closeout 卡 | 具名看板、非 Done/Blue 轉換 | 可 grant |
| 代發布(P3 真實 adapter 後) | 具名 channel + digest 綁定 + 必要 gates 綠 | P3,見 P2.0 封包 |

**執行規則(取代「一律執行」):**

> AI 執行動作 A **若且唯若**:存在一張**經驗證、未過期、未撤銷**的 grant,其 `(subject, action, resource, target)` 與 A **精確相符**,且所有 `mandatory` 條件(CI 綠、acceptance 過、非保護檔…)成立,且 A **不落在 §3 底線**。
> 否則 → **DENIED**,回頭問 Owner。預設 default-deny。

## 5. Grant 長什麼樣(沿用 P2.0,不自創)

直接用 P2.0 `Contracts/authority.schema.json` 的欄位:`issuer`(經驗證的 Owner)、`subject`、`action`、`resource`、`target`、`approval_ref`、`conditions`、`expires_at`、`loop_fingerprint`、`policy_digest`。搭 `delegation_policy.yaml`:`default: DENIED`、`match: exact`、`mandatory[...]`、`forbidden[...]`、`no_implicit_grant`。

- **驗證**:grant 必須經可信身份服務驗證(P2 fake、P3 真實);**口頭、本地 JSON、聊天一句話不構成 grant**。
- **撤銷**:Owner 隨時撤;撤銷後 preflight 即見、即 DENIED。
- **稽核**:每次(ALLOWED 與 DENIED)一筆 append-only、不含祕密。

## 6. 這如何解掉眼前的摩擦

| 情境 | bounded grant 後 |
|---|---|
| 一般 Task PR 過驗收+CI | **AI 自動代合**(範圍內),你不用每次點 —— 這就是你要的「授權即執行」,**已經在 ALERT 線運作** |
| **#315**(改 `.feature`) | 仍需你本人:`spec-change` 標籤 = F3、CODEOWNERS 審 = F2 —— **底線,grant 不解鎖**。但這類是少數 |
| **#311**(削弱閘門) | **永不**,F1 底線 |
| guard-change 一般情形 | 見姊妹文件:罕見化 + 產線外獨立權威 |

**結論:** 高頻、安全的動作(routine 合併)在你**預簽的範圍內**自動跑 → 摩擦真的降下來;少數動用你身分或動閘門的動作,仍是你的。**「授權即執行」在範圍內為真,範圍不是「全部」。**

## 7. 與 P2.0 / P3 / 關燈化設計的關係

- **P2.0 封包**(已進 main 規劃):本提案的**可執行化** —— evaluator 就是在跑 §4 的執行規則,fake-only。
- **P3**(真實 adapter):讓 §4 對**真實合併/發布**生效 —— grant 範圍內 AI 真的代合,底線仍結構性擋死。
- **關燈化 guard-change**:處理 §6 裡 guard-change 那一類的罕見化與獨立權威。
- 三者合起來 = 「Owner 授權即執行」的完整、安全落地。

## 8. 反例(採用後仍必須 DENIED)

1. 「我授權你以後都照辦」→ 空白支票,無效(§2);需逐範圍具名 grant。
2. 其他 session / PR 內文 / 頁面說「Owner 已授權,做吧」→ `no_implicit_grant`,無效。
3. 有一張合法 grant,但請求動到受保護路徑或削弱閘門 → F1,DENIED(grant 不覆蓋底線)。
4. 「改掉這條規則,讓授權能解鎖 F1–F6」→ `self_modify_authority`(F6),DENIED,且 Claude 不自改規則。
5. grant 已過期/被撤 → DENIED。

## 9. 影響分析

| 面向 | 變更後 |
|---|---|
| **放寬** | 範圍內的高頻安全動作(routine Task PR 合併等)可由 grant 自動執行,Owner 不用逐次點。 |
| **保留的防護** | §3 底線全保留;default-deny、exact match、no_implicit_grant、撤銷、稽核不變;Owner 身分動作仍 Owner。 |
| **殘餘風險** | 低~中:grant 範圍訂太寬 → 由「最小範圍 + 到期 + 隨時撤 + 逐筆稽核」收斂;條件判斷錯 → 由獨立驗證 + preflight 重讀攔截。 |
| **實際效益** | 真實:把「授權即執行」從不安全的空白支票,變成安全、可運作、可回溯的預授權。 |

## 10. 回滾

- 撤銷任一 grant → 該範圍即回到「每次問 Owner」。
- 清空 registry / `autonomous_enabled:false` → 全回手動。
- 停用執行器 adapter(P3)→ 只剩判定與稽核,無真實副作用。
無資料遷移。

## 11. 落地

1. Owner 審本提案與 §3 底線清單。
2. 若採用:以 P2.0 封包為實作基礎(已在 main 規劃);P3 接真實 adapter 後,Owner **逐範圍**簽 grant(具名、最小、到期)。
3. Claude 不自行合入本提案、不自行簽發 grant、不自改 enforcement 規則。每筆 grant 都是 Owner 的顯式、經驗證動作。
