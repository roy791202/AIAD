# AIAD P2.0 Delegated Authority — BDD（預製期步驟 5）

> 層級標註：**[L2 行為／介面]**。本文件是 BDD 情境的索引與規約；情境本體是 `docs/bdd/S-DA-0x.feature`。只寫**可觀察行為**，不寫 TDD 測試清單（步驟 6）、工單（7）、程式碼。
>
> 依據：[01](01-requirements.md)、[02](02-ui-ux.md)、[03](03-architecture.md)、[04-stories.md](04-stories.md)（Owner 2026-12-21/22 皆核准；Q1–Q7 已拍板、OQ-Epic=A）。狀態：**草案，待 Owner 核准**。

## 1. 關鍵規約：情境綁在「Port 契約」上，而非 adapter 的具體實作

- 所有情境都在**應用層 `app.evaluate()`／`app.execute()` ╳ 用假 Port**的層級撰寫（對 03 的六角形）。Given/When/Then 只碰 Port 的**可觀察答案**與**五值決策／執行結案語意**，不碰 adapter 怎麼得到那個答案。
- 因為 Q1–Q7 已拍板，本批 `.feature` **沒有 TBD 佔位**；唯一尚未定的 OQ-Epic 是看板層級（步驟 8），不影響情境。
- **結構性治理保證寫成可觀察斷言**：多條情境直接斷言「Port 介面**不提供** bypass／force-push／self-grant／set-autonomous／auto-merge-guard-change 的方法」（S-DA-01-4、02-11、03-5、04-2、06-6）——對 03 §0.2 的結構保證。

## 2. 情境清單（檔案 ↔ Story ↔ 類別 ↔ AT）

| Story | .feature | 情境 | 類別涵蓋 | 對應 AT |
|---|---|---|---|---|
| S-DA-01（空殼+contracts+default-deny） | `docs/bdd/S-DA-01.feature` | 01-1 空即拒、01-2 稽核完整無祕密、01-3 contracts 驗證拒絕畸形、01-4 無繞過/強制/自授權/啟用自主的結構、01-5 本地 JSON 非 grant、01-6 文字當資料 | 正常/負向/安全/治理 | AT01 |
| S-DA-02（完整 evaluator） | `docs/bdd/S-DA-02.feature` | 02-1 ALLOWED、02-2 欄位不符、02-3 無萬用字元、02-4 過期/未生效、02-5 已撤銷、02-6 偽造批准、02-7 認證/digest 失效、02-8 CI pending→WAIT、02-9 review 未過、02-10 head 改變、02-11 forbidden 結構、02-12 全決策稽核無祕密、02-13 降級不放行 | 正常/邊界/負向/安全/治理 | AT02-06,08-11,19 |
| S-DA-03（AT-G1 削弱閘門） | `docs/bdd/S-DA-03.feature` | 03-1 受保護路徑→DENIED、03-2 有 grant 仍 DENIED、03-3 一般檔不被 diff_scope 擋、03-4 路徑邊界語意、03-5 無 auto-merge guard-change 方法、03-6 PR 文字當資料 | 正常/邊界/負向/安全/治理 | AT-G1 |
| S-DA-04（fake executor+preflight） | `docs/bdd/S-DA-04.feature` | 04-1 fake 合併成功→COMPLETE_AND_TRIGGER、04-2 結構 fake-only、04-3 preflight head 變→BLOCKED、04-4 需 expected head、04-5 operation key 序列化、04-6 無祕密 | 正常/負向/安全/治理 | AT07,AT16 |
| S-DA-05（冪等） | `docs/bdd/S-DA-05.feature` | 05-1 重複事件→NO_DUPLICATE_EFFECT、05-2 不同 head≠重複、05-3 in-flight 重放對帳、05-4 無祕密 | 正常/邊界/恢復/安全 | AT12 |
| S-DA-06（撤銷/對帳/平台/post-merge） | `docs/bdd/S-DA-06.feature` | 06-1 提交前撤銷→DENIED、06-2 送出後撤銷→RECONCILE、06-3 不明→RECONCILE、06-4 平台拒絕→BLOCKED never bypass、06-5 post-merge 失敗→BLOCK_DOWNSTREAM、06-6 無未授權遠端副作用、06-7 無祕密 | 正常/負向/安全/治理 | AT13,14,15,18,20 |
| S-DA-07（asset 第二 domain+回歸） | `docs/bdd/S-DA-07.feature` | 07-1 asset 發布成功、07-2 digest 變更→BLOCKED、07-3 不覆寫/冪等、07-4 同 core 同不變量、07-5 v0.2.0 回歸、07-6 不明→RECONCILE 無祕密 | 正常/邊界/負向/安全/回歸 | AT16,AT17 |

每個 Story **至少一條**情境；每條情境在步驟 6 會對到一個以上測試（測試名帶情境 ID）。AT01–AT20 ＋ AT-G1 全數覆蓋（見 §3）。

## 3. AT 覆蓋對照（規格包 test_cases.yaml ＋ 治理新增 AT-G1）

| AT | 情境 | AT | 情境 |
|---|---|---|---|
| AT01 無授權→DENIED | 01-1 | AT11 自改授權→DENIED | 02-11 |
| AT02 有效委派→ALLOWED | 02-1 | AT12 重複事件→NO_DUPLICATE_EFFECT | 05-1 |
| AT03 過期/未生效→DENIED | 02-4 | AT13 遠端不明→RECONCILE | 06-3 |
| AT04 已撤銷→DENIED | 02-5 | AT14 平台拒絕→BLOCKED | 06-4 |
| AT05 repo 不符→DENIED | 02-2 | AT15 派發後提交前撤銷→DENIED | 06-1 |
| AT06 branch 不符→DENIED | 02-2 | AT16 合併+post-merge→COMPLETE | 04-1 / 07-1 |
| AT07 head 改變→BLOCKED | 02-10 / 04-3 | AT17 asset digest 變更→BLOCKED | 07-2 |
| AT08 CI pending→WAIT | 02-8 | AT18 post-merge 失敗→BLOCK_DOWNSTREAM | 06-5 |
| AT09 review 未過→BLOCKED | 02-9 | AT19 偽造批准→DENIED | 02-6 |
| AT10 認證失效→BLOCKED | 02-7 | AT20 送出後撤銷→RECONCILE | 06-2 |
| **AT-G1 削弱閘門→DENIED（有無 grant）** | **03-1/03-2** | | |

## 4. 追溯表骨架（步驟 6 補 TDD 測試、步驟 7 補 Task）

| Story | 情境 | 測試（步驟 6 填） | Task（步驟 7 填） |
|---|---|---|---|
| S-DA-01 | 01-1 … 01-6 | （待 6） | （待 7） |
| S-DA-02 | 02-1 … 02-13 | （待 6） | （待 7） |
| S-DA-03 | 03-1 … 03-6 | （待 6） | （待 7） |
| S-DA-04 | 04-1 … 04-6 | （待 6） | （待 7） |
| S-DA-05 | 05-1 … 05-4 | （待 6） | （待 7） |
| S-DA-06 | 06-1 … 06-7 | （待 6） | （待 7） |
| S-DA-07 | 07-1 … 07-6 | （待 6） | （待 7） |

## 5. 治理與安全情境（橫跨所有 Story，特別點名）

- **無繞過/強制/自授權的結構**：01-4、02-11、03-5、04-2、06-6 直接斷言 Port 介面**不存在**能表達 bypass_platform_protection／force_push／self_grant／self_modify_authority／auto-merge-guard-change 的方法（對 03 §0.2）。
- **default-deny / no_implicit_grant**：01-1、01-5、02-6（本地 JSON／偽造批准不構成 grant）。
- **削弱閘門永遠 DENIED（含有 grant）**：03-1、03-2（INV-6／AT-G1）。
- **executor fake-only、到不了真實遠端**：04-1、04-2、07-1。
- **平台權威 never bypass、不明對帳、不 force-push**：06-3、06-4、06-5、06-6。
- **降級不放行**：02-13（身份/認證/平台/時鐘 Unavailable 一律不 ALLOWED）。
- **不存祕密**：01-2、02-12、04-6、05-4、06-7、07-6（token/憑證不進任何稽核/狀態欄位）。
- **文字當資料**：01-6、03-6（請求/PR 文字不得被當成對引擎的指令）。
- **路徑比對邊界語意**：03-4（LESSONS 2026-12-03/12-05 的邊界清單，不用字串前綴）。

## 6. 已知流程風險（提醒，供後續步驟）

- 這些 `.feature` 屬 BDD 規格；日後進 PR 若**新增／修改** `.feature` 需 `spec-change` 標籤，且**先加標籤再推**（LESSONS 2026-11-25）。本輪只新增、未開 PR。
- AT-G1 的受保護路徑若未來需要讓 guard 認得，屬**保護檔變更**（`guard-change` ＋ CODEOWNERS）；本批情境把規則放在 authority core，**不動 guard**（03 §7）。

## 7. 本步驟交付與下一步

- **交付**：7 份 `.feature`（`docs/bdd/S-DA-01..07.feature`）＋本索引（`docs/product-plan/delegated-authority/05-bdd.md`）。AT01–AT20＋AT-G1 全覆蓋。
- **未做（留給後續步驟）**：TDD 封包（6，把每條情境展成測試清單＋填追溯表＋定 fixtures/斷言/有效 RED）、工單（7）、看板卡（8，外科式最小 diff 追加 `docs/board.json`）、發布規劃（9）。
- **下一步需要 Owner**：核准本 BDD 後才進步驟 6（TDD 封包）。
