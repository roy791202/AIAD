---
trigger: model_decision
description: "圖片／影片生成工具外部參考：要規劃或檢討生成功能、生成介面的 UI/UX、或從 Hugging Face 下載模型的流程， 想知道線上服務與本機離線工具怎麼做、踩過哪些坑時使用。列出共通做法與失敗模式，並指出三份分類參考；只讀當下需要的那一份。"
---
# 圖片／影片生成工具外部參考

> 先讀主索引 [ai-dev-pipeline](../../.agents/skills/ai-dev-pipeline/SKILL.md)。本檔是**外部調研**，不是規則，也**不代表本產品已決定要做生成功能**；與主索引衝突時以主索引為準。要把某個外部做法變成本專案的需求或規則，回預製期走工單。
> 調研日 2026-12-18。模型版本、方案、服務存廢變動極快，引用任何一筆前先開連結重查；參考檔裡標「未查證」的不可當成事實引用。
> 本 skill 只提供參考資料：不要因為讀了它就下載或安裝任何模型或工具，也不要把 token 或金鑰寫進任何檔案。

## 一、什麼時候讀哪一份

| 你正在… | 讀 |
|---|---|
| 參考本機離線工具的功能、介面版面、佇列與記憶體管理，或查開源模型大約要多少 VRAM | [references/local-tools.md](../../.agents/skills/ai-dev-genmedia-landscape/references/local-tools.md) |
| 參考線上服務的功能、點數與成本預覽、佇列分級、失敗計費規則 | [references/hosted-services.md](../../.agents/skills/ai-dev-genmedia-landscape/references/hosted-services.md) |
| 設計模型下載：Hugging Face 的指令與 API、快取、token 與需授權模型、鏡像、檔案格式，以及既有工具的下載體驗 | [references/model-download.md](../../.agents/skills/ai-dev-genmedia-landscape/references/model-download.md) |

## 二、功能面的共通項目

| 類別 | 常見功能 | 代表 |
|---|---|---|
| 圖片生成 | 文生圖、圖生圖、inpaint／outpaint、放大 | 幾乎所有工具 |
| 圖片控制 | ControlNet、IP-Adapter、LoRA、參考圖維持角色與風格一致 | ComfyUI、SD.Next、Krita AI Diffusion；線上的 Ideogram、Recraft |
| 影片生成 | 文生影片、圖生影片、首尾幀、多關鍵幀、延長、循環 | WanGP、LTX Desktop；線上的 Kling、Google Flow |
| 影片編輯 | 影片轉影片、重拍局部、表演驅動 | Runway、Luma、LTX Desktop |
| 音訊 | 影片原生帶音訊與對白，線上服務越來越常見 | Kling、Black Forest Labs、ByteDance Seedance |
| 自動化 | 佇列、批次、工作流程存檔與分享、API 或無頭模式、擴充 | ComfyUI、WanGP、Runway |
| 專業輸出 | HDR／EXR、SVG、圖層 | Luma、Recraft、Ideogram |

## 三、UI/UX 的共通做法

| # | 做法 | 離線工具的例子 | 線上服務的例子 |
|---|---|---|---|
| 1 | 兩層介面：簡單表單蓋在進階節點圖上 | SwarmUI 的兩個分頁、ComfyUI App Mode、InvokeAI 工作流程轉表單 | Runway Workflows、Firefly Graph、Krea Nodes |
| 2 | 參數嵌在輸出檔裡，拖回來就能還原 | ComfyUI、A1111 PNG Info、StabilityMatrix | — |
| 3 | 預設組把模型與參數綁在一起 | Fooocus、Forge Neo、Krita AI Diffusion | Leonardo Blueprints |
| 4 | 佇列可取消，只重跑有變動的部分 | ComfyUI、Krita AI Diffusion、LTX Desktop（跨重啟保留） | 快速扣點對慢速不限量兩種佇列（Midjourney Relax、Leonardo Relaxed；Runway 的 Explore 模式正隨方案退場） |
| 5 | 漸進式即時預覽 | A1111、FramePack 逐段長出影片 | OpenAI API 串流回傳部分影像 |
| 6 | 先草稿再強化 | — | Google Flow 360p 草稿、Kling、Luma |
| 7 | 以畫布為中心的編輯 | InvokeAI、Krita AI Diffusion、Draw Things | Firefly Boards、OpenAI 點選留言編輯 |
| 8 | 自動記憶體管理加手動覆寫 | ComfyUI、Forge 的 GPU Weight、WanGP 的 profile | — |
| 9 | 依硬體決定能做什麼，不夠就隱藏本機功能、改用 API 或雲端運算 | LTX Desktop（隱藏本機生成、保留 API）、Draw Things（可選雲端運算） | — |
| 10 | 執行前顯示這次要花多少 | — | Ideogram 執行鈕報價、Google Flow 提示框、Recraft 回應欄位 |
| 11 | 模型選擇器加各模型能力對照表 | StabilityMatrix 模型瀏覽器 | 多數線上 App 都代理別家模型 |
| 12 | 代管式安裝與共用模型庫 | Comfy Desktop、StabilityMatrix、Pinokio | — |

模型下載的 14 項做法（下載前清單、只抓需要的檔、相依一起排、硬體適配提示、可保存的佇列、需授權模型流程、token 衛生等）在 [references/model-download.md](../../.agents/skills/ai-dev-genmedia-landscape/references/model-download.md) 第 9 節。

## 四、最該記住的失敗模式

1. **生成失敗卻扣了點數**：線上服務最常見的抱怨，各家退點規則不一，失敗與被內容審核擋下時怎麼算要事先查清楚。
2. **默默變慢或默默失敗**：Windows 退回系統記憶體只是變慢不報錯；下載殘檔到載入時才出錯。
3. **重複存好幾 GB 的模型**：Windows 沒有符號連結時快取不去重，匯入又再複製一份。
4. **401 與 403 分不清**：私有 repo 看起來像不存在；已登入但沒接受授權是另一種錯誤。使用者不知道該加 token 還是去網頁按同意。
5. **Token 外洩**：出現在命令列、shell 歷史、除錯 log 與設定檔。
6. **Pickle 格式可執行任意程式**：預設只收 safetensors 與 GGUF。
7. **擴充與啟動器**：相依衝突是最大問題來源，擴充與安裝腳本都能執行任意程式。
8. **輸出與強化有期限**：線上服務的輸出網址約 24 小時過期（Ideogram、Recraft），Seedance 的草稿 7 天內不強化就作廢。
9. **工具與服務壽命短**：A1111 與 Forge 停更，Sora 停止服務，多家方案退場。只參考做法，不要深度耦合。
10. **假冒網站**：熱門開源工具有冒名下載站。

各類的完整清單在三份參考檔的最後一節。
