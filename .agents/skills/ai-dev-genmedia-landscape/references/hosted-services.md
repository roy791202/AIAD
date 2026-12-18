# 線上的圖片／影片生成服務與 API 平台

> 調研日：2026-12-18，來源為各家官方產品頁、文件與說明中心。模型版本、方案與服務存廢變動很快，這裡記的是當日官方頁面的說法，引用前一定要重查。
> 兩個限制：(1) Midjourney 文件與 Runway 說明中心當日擋掉直接抓取，這兩家的內容靠官方頁面的搜尋摘要；(2) 多數 App 的畫面在登入後才看得到，所以沒有引用說明頁的版面描述一律視為未查證。
> 這份只描述別人怎麼做；本專案的規則仍以 [ai-dev-pipeline](../../ai-dev-pipeline/SKILL.md) 為準。

## 1. 各家服務

| 服務 | 當日旗艦模型與 API | 功能 | UI/UX 與計費做法 | 文件或使用者記載的限制 |
|---|---|---|---|---|
| [Midjourney](https://www.midjourney.com) | V9 自 2026-12-09 起為預設，V8.1／V8.2 與 V7 仍可選（未查證）。沒找到公開 API（未查證） | 文生圖、moodboard、風格參考、個人化、編輯器、平移。影片是圖生影片：基本 5 秒，每次延長 4 秒，最長 21 秒，可循環、指定結尾幀 | 提示列加動態牆；參數是 `--旗標`，面板同步顯示；資料夾；訂閱制，分 Fast GPU 時間與 Relax 模式 | 影片的 Relax 只有高階方案且限 SD 畫質；HD 影片只能 Fast。原生音訊沒有文件 |
| [OpenAI](https://chatgpt.com)（[API 文件](https://developers.openai.com)） | gpt-image-2、2.5、2.6。**Sora 已停止服務**：App 於 2026-04-26、API 於 2026-09-24，沒有一對一的替代品。API 公開，依 token 計費 | 生成、編輯、提示引導的遮罩、多張參考圖、標註圖層引導的編輯、SVG 與 GIF 輸出、多輪編輯、串流回傳部分影像 | 聊天介面加圖片庫；編輯器可點選一處再描述要改什麼；API 回傳 `revised_prompt` | 來源標記用 C2PA 加 SynthID，說明中心承認 metadata 可被移除、裁切與截圖會削弱偵測 |
| [Google Flow](https://labs.google/flow)（[AI Studio](https://aistudio.google.com)） | 影片：Gemini Omni Flash 1.2（3–15 秒、原生音訊（未查證）、影片編輯、延長、放大）與 Veo 3.1 Lite（首尾幀、ingredients）。圖片：Nano Banana 3 等，最多 14 張參考圖。Whisk 與 ImageFX 已併入 Flow。Imagen 現況未查證。API 公開 | 文生影片、圖生影片、影片轉影片、延長、放大 | 提示框的設定區直接顯示點數成本；有 360p 草稿級，成本是 720p 的三分之一；點數在開始時扣，失敗或被安全過濾時約一小時內退回 | 社群有生成失敗卻沒退點數的回報 |
| [Runway](https://runway.com) | Gen-4.5（生成）、Aleph 2.0（影片編輯）、Act-Two（表演擷取）；同時代理多家第三方模型。API 公開，按秒或按張計費，有查詢任務成本的 API | 影片生成與編輯、表演驅動、HDR 轉換 | Workflows 節點編輯器（可由代理依自然語言建立）；以描述搜尋素材；Explore 模式（不扣點、較慢、限並行；正隨 Unlimited 方案退場，見右欄）對 Credits 模式 | Unlimited 方案已於 2026-06-01 停止新訂閱，既有訂戶自 2026-12-01 起轉到沒有 Explore 模式的 Max 方案（依說明中心的搜尋摘要）；只有生成錯誤才自動退點，API 上被內容審核擋下的請求照常收費（這條計費規則未查證） |
| [Kling](https://kling.ai) | Kling 4.5 Preview（單次 3–45 秒、由提示產生多鏡頭、多語對白與對嘴、原生音樂音效、先草稿再強化）與 Kling 4.0（最長 30 秒、Omni Reference、最多 10 個關鍵幀）。API 公開 | 文生與圖生影片、關鍵幀、參考一致性 | App 內訂閱點數 | 4.5 Preview 只能用關鍵幀模式，沒有 Omni Reference |
| [Luma Dream Machine](https://lumalabs.ai) | Ray3.2／Ray3.14（影片，HDR 與 EXR 成本 2–3 倍）、Uni-1.1（圖片）。API 在定價頁沒提（未查證） | Ray3 Modify（保留表演的影片轉影片）、首尾幀、草稿升級到 4K HDR | 訪客編輯權限；Team 方案有專案、共用點數、分析 | Ray3.14 的 HDR 限 5 秒 |
| [Pika](https://pika.art) | 旗艦型號與各工具當日未查證（有來源說 2026-09 改版後 App 清單變了）。API 未查證 | — | 訂閱點數加儲值（365 天有效）；連免費方案都沒有浮水印 | — |
| [MiniMax Hailuo](https://hailuoai.video)（[平台](https://platform.minimax.io)） | Hailuo 3.0（發布說明日期 2026-07-31）。第三方說最長 15 秒、2K、原生立體聲、開放權重（未查證）。API 公開，按秒計費 | 文生與圖生影片 | 消費端介面未查證 | — |
| [Adobe Firefly](https://firefly.adobe.com) | Firefly Image Model 5、Firefly Video Model，並代理多家夥伴模型 | 圖片與影片編輯器、音訊工具（語音、音樂、音效、配音） | Boards（情緒板畫布）；Firefly Graph（Beta 節點工作流程）；訂閱點數不累計，並行數依方案 2–8 | 自動附 Content Credentials；夥伴模型是否適用由使用者自負 |
| [Leonardo](https://leonardo.ai) | Lucid Origin 與 Phoenix（當日旗艦未查證）。API 公開，另以美元計費 | 圖片生成、即時畫布 | Flow State（捲動的變化牆）；Blueprints（包好的多步驟流程）；網頁可直接匯出 API 程式碼；token 訂閱有結轉，用完後進 Relaxed 模式但只限部分模型 | — |
| [Ideogram](https://ideogram.ai) | Ideogram 4.5（字體排印、精準編輯、remix）、Vector（SVG）。API 公開（非同步加 webhook） | 圖層、延伸、加文字、遮罩 inpaint、風格參考、已存角色、從試算表批次最多 500 條提示 | 執行鈕上直接顯示本次成本報價 | 新帳號要買點數或訂閱才能生成；輸出網址 24 小時後過期 |
| [Krea](https://www.krea.ai) | Krea 3、Krea 2 Large，並代理第三方模型。API 有獨立定價頁 | 即時生成、放大、節點、App Builder、LoRA 訓練、對嘴、3D | 運算單位制（免費每日、付費每月） | 免費方案沒有影片、節點與商用授權；定價頁上的價格自相矛盾 |
| [Black Forest Labs](https://bfl.ai)（[playground](https://playground.bfl.ai)） | FLUX 3／3.1 Image 與 FLUX 3／3.1 Video（含音訊、20 秒上限、有草稿級）；FLUX.2 系列仍支援。API 公開 | 放大、外擴、擦除、試穿、影片編輯 | 影片按秒、FLUX 3 圖片按級距、FLUX.2 按百萬像素計費 | — |
| [Stability AI](https://platform.stability.ai) | Stable Image Ultra 與 Core；Stable Audio。API 公開 | 編輯／放大／控制套件與影片的現況未查證 | 只對成功的結果扣點；審核擋下回 403，退役端點回 410（未查證） | — |
| [Higgsfield](https://higgsfield.ai) | 聚合型工作室，代理多家模型 | 畫布、平行生成 2–20 支影片 | 訂閱點數不累計；「Unlimited」有模型與時間限制，排在標準佇列 | 使用者抱怨無限方案佇列慢、退款被拒、非預期續訂 |
| [ByteDance Seed](https://seed.bytedance.com) | 夥伴頁面列 Seedance 2.5 與 Seedream 5.5／5.0 Pro；官方頁面仍記 Seedance 2.0。Dreamina／即夢未查證 | 影音同步生成，可用文字、圖片、音訊、影片當參考；先草稿再強化 | 經 BytePlus playground 與 API 提供 | 草稿要在 7 天內強化 |
| [Recraft](https://www.recraft.ai) | V4.1 與向量版本。API 公開，按張計單位 | 由參考圖建立自訂風格、inpaint／outpaint、去背、向量化、放大 | 每個 API 回應都帶本次 `credits` 成本欄位 | 輸出網址約 24 小時過期 |
| [fal.ai](https://fal.ai) | 聚合型 API | — | 按張、百萬像素或秒從預付點數扣；伺服器錯誤與排隊時間不收費 | — |
| [Replicate](https://replicate.com) | 聚合型 API | — | 按輸出或硬體秒數計費；私有模型上線期間含閒置都收費 | — |

## 2. 跨服務的共通做法

1. **多模型集散地**：幾乎每家 App 都轉售對手的模型，所以「模型選擇器＋各模型能力對照表」成了核心介面（Runway、Firefly、Luma、Krea、Higgsfield、Ideogram）。
2. **先草稿再強化**：先出便宜的低解析度預覽，滿意再升級（Flow 的 360p、Kling 4.5、Seedance 2.5、FLUX 3 Video Draft、Luma）。
3. **兩種速度的佇列**：快速扣點對慢速不限量（Midjourney Relax、Leonardo Relaxed、Higgsfield Unlimited；Runway Explore 正隨 Unlimited 方案退場）。
4. **點數制加事前成本預覽**：成本隨模型、解析度、長度、有無音訊而變（Ideogram 執行鈕報價、Flow 提示框、Recraft 回應欄位、Runway 成本 API）。
5. **失敗與審核的計費規則各家不同**：Flow 失敗或被過濾會退；fal 不收伺服器錯誤。Runway 與 Stability 的規則未查證。
6. **以參考圖維持一致性**：多張參考圖、角色、風格參考、moodboard。
7. **關鍵幀與延長**：首尾幀、多關鍵幀、延長、循環。
8. **影片原生帶音訊與對白**越來越常見（Kling、FLUX 3 Video、Seedance；Google Flow 的未查證）。
9. **用指的或用對話來編輯**：標註圖層與點選留言（OpenAI）、多輪編輯（Gemini）、影片轉影片編輯（Aleph 2.0、Ray3 Modify）。
10. **節點工作流程與代理**：Runway Workflows、Firefly Graph、Krea Nodes、Leonardo Blueprints。
11. **專業輸出格式**：HDR／EXR、4K 以上、SVG、圖層（ProRes 與 alpha 輸出的說法未查證）。
12. **來源標記**：C2PA 與 SynthID，官方自己也說可被移除或削弱。

## 3. 這一類文件記載的失敗模式

- **生成失敗卻扣了點數**：最常見的抱怨，各家退點規則不一。
- **服務關閉與模型退役**：Sora 的 App 與 API、Veo 3.1 Preview API、Whisk／ImageFX 併入 Flow。
- **輸出網址會過期**：Ideogram 與 Recraft 約 24 小時（其他服務更短的說法未查證），沒有及時存檔就拿不回來。
- **強化期限**：Seedance 的草稿要在 7 天內升級（其他服務的期限未查證），過期作廢。
- **慢速佇列**：排很久、部分模型不適用、方案整個退場。
- **功能不能併用**：例如 Kling 4.5 Preview 沒有 Omni Reference。
- **解析度綁方案**：HD 或 4K 只開給高階方案。
- **定價頁不透明或自相矛盾**。
