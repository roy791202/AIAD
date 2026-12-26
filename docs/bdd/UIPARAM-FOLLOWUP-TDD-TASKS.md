# UIPARAM Follow-up — TDD 測試清單、子 Task、追溯表

- 產出：2026-12-17（預製期第 6–7 步）
- 父 Epic：PRODUCT-WIRE-20261024
- 範圍：4 張 fix Story（B3-07B 已 drop）+ 1 張 B5 確認表 Task
- 測試執行慣例：`node --test`，檔名 `*.test.cjs`，放在 `apps/sgenaxis-desktop/ui/`；以 `node:test` + `node:assert/strict`，用 `node:vm` 把 `app.js` 的目標函式切片在沙箱執行（既有測試的做法）。

---

## ⚠️ 先決交互決策：B3-ESML 與 B3-NUM2 共用同一個驗證器

兩張 Story 都動數值驗證：
- **B3-NUM2** 放寬 **Inspector** 的驗證器（`sizeOrAuto` app.js:8491、tokens :9827、timeout :9873）：接受 `"1.0"`/`"1e3"` 這類整數等值寫法、加 `MAX_SAFE_INTEGER` 上界。
- **B3-ESML** 讓 **esml 匯入**路徑（`archDocFromXml` :5765）套用「和 Inspector 相同」的驗證器。

問題：B3-ESML 目前核准的 BDD 範例寫 `"1e3" → auto（拒絕）`，但 B3-NUM2 一旦放寬驗證器，`"1e3"` 會變成 `1000`。若兩張都要 esml 與 Inspector 一致，這三列 esml 範例（`"1e3"` 的 width/tokens/timeout）會被 B3-NUM2 覆蓋。

**建議(待你確認)**：採「單一共用驗證器」——
1. 實作順序：**B3-NUM2 先**（升級共用驗證器），**B3-ESML 後**（讓 esml 呼叫同一個已升級的驗證器）。B3-ESML 相依 B3-NUM2。
2. 據此把 B3-ESML.feature 的三列 `"1e3"` 範例由「auto／drop／600」改為「1000」（`"1.5"` 仍 → auto，因為非整數值）。其餘 esml 範例(負數、0、blank、abc、1.5)不變。
3. 好處：esml 與 Inspector 永遠一致、驗證邏輯不重複(DRY)。代價：B3-ESML 不能先於 B3-NUM2 合併。

替代方案：esml 走自己一套較嚴格、不放寬的驗證器(重複邏輯、無相依)——不建議。

> 下面的測試清單以「採建議」為前提撰寫；若你選替代方案我再改。

---

## S-UIPARAM-FIX-B3-NUM2（先做）

- 測試檔：`arch-inspector-numbers.test.cjs`（**擴充**既有；切 `sizeOrAuto` 與 tokens/timeout 套用邏輯）
- 層級：單元
- RED 依據：現行 `/^[0-9]+$/` 拒絕 `"1.0"`/`"1e3"`，且無上界 → 斷言失敗。

| 測試名稱 | 情境 | 斷言重點 |
|---|---|---|
| `S-UIPARAM-FIX-B3-NUM2-1 width accepts integer-equivalent` | NUM2-1 | `"1.0"→1`、`"1e3"→1000`、`"2e1"→20`、`"1.5"→auto`、`"0.0"→auto` |
| `S-UIPARAM-FIX-B3-NUM2-2 tokens accepts integer-equivalent` | NUM2-2 | `"1e3"→1000`、`"5.0"→5`、`"0"→0`、`"1.5"→保留 7` |
| `S-UIPARAM-FIX-B3-NUM2-3 reject beyond MAX_SAFE_INTEGER` | NUM2-3 | `9007199254740991→收`、`...992→保留`、`99999999999999999999→保留` |
| `S-UIPARAM-FIX-B3-NUM2-4 timeout integer-equivalent` | NUM2-4 | `"1e2"→100` |
| `S-UIPARAM-FIX-B3-NUM2-5 plain-integer regression` | NUM2-5 | `"64"→64`、blank 保留、`"-5"→auto`、`"abc"→auto` |

- 子 Task：**PD-UIPARAM-FIX-B3-NUM2-01**（~2h）
  - 允許改：`apps/sgenaxis-desktop/ui/app.js`（驗證器 :8491-8502、:9827-9832、:9873-9879）、`arch-inspector-numbers.test.cjs`
  - 相依：無
  - 完成定義：NUM2-1..5 GREEN，且既有 B3-NUM 測試仍 GREEN
  - 做法：驗證器改為 `const n = Number(t.trim()); 收受 iff Number.isFinite(n) && Number.isInteger(n) && n <= Number.MAX_SAFE_INTEGER && n >= <field-min>`；各欄 min 與 blank/auto 行為不變。

## S-UIPARAM-FIX-B3-ESML（後做，相依 NUM2）

- 測試檔：`arch-esml-import-numbers.test.cjs`（**新增**；切 `archDocFromXml`，提供 `DOMParser` 替身解析 esml XML）
- 層級：單元
- RED 依據：現行 `archDocFromXml` 用裸 `Number()`（:5840-5900），不套規則 → 斷言失敗。

| 測試名稱 | 情境 | 斷言重點 |
|---|---|---|
| `S-UIPARAM-FIX-B3-ESML-1 legal integers unchanged` | ESML-1 | width 120／height 32／tokens 500／timeout 600 原樣 |
| `S-UIPARAM-FIX-B3-ESML-2 width/height positive-int rule` | ESML-2 | `1→1`、`0→auto`、`-5→auto`、`1.5→auto`、`1e3→1000`、blank/abc→auto |
| `S-UIPARAM-FIX-B3-ESML-3 tokens non-negative-int rule` | ESML-3 | `0→0`、`500→500`、`-1/1.5→null`、`1e3→1000`、blank→null |
| `S-UIPARAM-FIX-B3-ESML-4 timeout positive-int-with-default` | ESML-4 | `1→1`、`600→600`、blank/0/-30/1.5→600、`1e3→1000` |
| `S-UIPARAM-FIX-B3-ESML-5 mixed esml lands clean` | ESML-5 | 無任何值是小數/負數/NaN |

- 子 Task：**PD-UIPARAM-FIX-B3-ESML-01**（~3h）
  - 允許改：`apps/sgenaxis-desktop/ui/app.js`（`archDocFromXml` :5765-5900）、新增 `arch-esml-import-numbers.test.cjs`
  - 相依：**PD-UIPARAM-FIX-B3-NUM2-01**（呼叫同一升級後驗證器）
  - 完成定義：ESML-1..5 GREEN，且既有測試仍 GREEN
  - 做法：抽出共用驗證器供兩路徑呼叫；esml 讀入後對 width/height/tokens/timeout 套用之；測試需實作支援 `querySelectorAll("nodes > node")` 與 `getAttribute` 的 DOMParser 替身。

## S-UIPARAM-FIX-B4-04B

- 測試檔：`designer-drag-zoom.test.cjs`（**擴充**既有）
- 層級：單元
- RED 依據：`onDesignPointerMove`（:14048-14049）除以快照 `designDrag.scale`，中途改 zoom 不生效 → 斷言失敗。

| 測試名稱 | 情境 | 斷言重點 |
|---|---|---|
| `S-UIPARAM-FIX-B4-04B-1 zoom raised mid-drag uses live zoom` | 04B-1 | 第二段位移以 zoom=2 換算(40 screen→20 board) |
| `S-UIPARAM-FIX-B4-04B-2 delta divided by current zoom` | 04B-2 | zoom 0.5→80、1→40、2→20 |
| `S-UIPARAM-FIX-B4-04B-3 constant zoom regression` | 04B-3 | zoom 全程 2：40→120；夾回 Form＋吸附行為與既有 B4-04 測試一致 |

- 子 Task：**PD-UIPARAM-FIX-B4-04B-01**（~2h）
  - 允許改：`apps/sgenaxis-desktop/ui/app.js`（`onDesignPointerMove` :14038-14052、`beginDesignDrag` :14075-14088）、`designer-drag-zoom.test.cjs`
  - 相依：無
  - 完成定義：04B-1..3 GREEN，且既有 B4-04 拖曳測試仍 GREEN
  - 做法：`onDesignPointerMove` 改用即時 `designZoom`(非 `designDrag.scale`)換算位移；移除/忽略快照 scale。

## S-UIPARAM-FIX-B2-02B

- 測試檔：`zone-chip-token.test.cjs`（**新增**；讀 `styles.css` 文字斷言規則）
- 層級：單元(CSS 文字檢查)
- RED 依據：:2667 現為寫死 `#6db3f2` → 「是 var(--status-running)」斷言失敗。

| 測試名稱 | 情境 | 斷言重點 |
|---|---|---|
| `S-UIPARAM-FIX-B2-02B-1 blue chip uses token` | 02B-1 | `data-zone="blue"` 規則 color 是 `var(--status-running)`，無 hex |
| `S-UIPARAM-FIX-B2-02B-2 --status-running value` | 02B-2 | `--status-running: #56a8ff` |
| `S-UIPARAM-FIX-B2-02B-3 other zone colors regression` | 02B-3 | gray/yellow/red/green 仍各自 var() |

- 子 Task：**PD-UIPARAM-FIX-B2-02B-01**（~1h）
  - 允許改：`apps/sgenaxis-desktop/ui/styles.css`（:2667）、新增 `zone-chip-token.test.cjs`
  - 相依：無
  - 完成定義：02B-1..3 GREEN

---

## PD-UIPARAM-CONFIRM-B5-01（Task，不是 Story，無 BDD）

- 產出：`docs/requirements-confirmation/ui-parameters/B5-designer-kind-props.json`(DRAFT，`decision` 全 null、`status` DRAFT) + README 的 B5 列更新 + `tools/ui_params/check_confirmations.py` 通過
- 範圍：UI Designer 各元件**種類專屬**屬性 `node.properties`(R-UI-24；B4 note 已指定放 B5)
- 交付後由 Owner 逐項 approve/modify/defer/drop(對應之後開 FIX 卡)
- 估算：~4h(確認表盤點本身；修程式另開卡)
- 相依：無(與 4 張 fix Story 平行)

---

## 追溯表（Story ↔ 情境 ↔ 測試 ↔ Task）

| Story | 情境 | 測試(帶情境 ID) | 子 Task |
|---|---|---|---|
| S-UIPARAM-FIX-B3-NUM2 | NUM2-1..5 | arch-inspector-numbers.test.cjs | PD-UIPARAM-FIX-B3-NUM2-01 |
| S-UIPARAM-FIX-B3-ESML | ESML-1..5 | arch-esml-import-numbers.test.cjs | PD-UIPARAM-FIX-B3-ESML-01（相依 NUM2-01）|
| S-UIPARAM-FIX-B4-04B | 04B-1..3 | designer-drag-zoom.test.cjs | PD-UIPARAM-FIX-B4-04B-01 |
| S-UIPARAM-FIX-B2-02B | 02B-1..3 | zone-chip-token.test.cjs | PD-UIPARAM-FIX-B2-02B-01 |

## 有效 RED 檢核（完成關卡）

| Task | 現行行為 | 期望 | RED? |
|---|---|---|---|
| B3-NUM2-01 | regex 拒 `1.0`/`1e3`；無上界 | 收整數等值；拒超界 | ✅ |
| B3-ESML-01 | esml 裸 `Number()` 不套規則 | esml 套共用驗證器 | ✅ |
| B4-04B-01 | 位移除以快照 scale | 除以即時 zoom | ✅ |
| B2-02B-01 | 寫死 `#6db3f2` | `var(--status-running)` | ✅ |

## 切片規則檢核

四張子 Task 都：BDD 情境 1–5 個、改檔 ≤2(含測試)、跨 ≤2 層、一輪可完成並通過 TDD、可獨立合併(B3-ESML 相依 B3-NUM2 先合併，不會留半成品)。
