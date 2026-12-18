# 本機離線的圖片／影片生成工具

> 調研日：2026-12-18，來源為各專案 GitHub README、releases 與官方文件。星數為當日約略值；標「未查證」者當日沒有在原始頁面確認，引用前要重查。
> 這份只描述別人怎麼做；本專案的規則仍以 [ai-dev-pipeline](../../ai-dev-pipeline/SKILL.md) 為準。

## 1. 生成介面

| 工具 | 狀態與技術 | 功能 | UI/UX 做法 | 文件記載的痛點 |
|---|---|---|---|---|
| [ComfyUI](https://github.com/Comfy-Org/ComfyUI)（約 152k，GPL-3.0） | 活躍；Python／PyTorch＋Web 前端；Windows、Linux、macOS；NVIDIA、AMD ROCm、Intel Arc、Apple Silicon | 圖片、編輯、影片、音訊、3D；可經「partner nodes」呼叫閉源模型（`--offline` 關閉）；本機 API；自訂節點 | 記憶體自動 offload，另有 `--lowvram`、`--reserve-vram`、`--cpu` 旗標可手動覆寫。節點畫布；左側欄（素材、節點庫、模型庫、工作流程、Apps）；右側屬性與錯誤面板；浮動的執行列有批次數與三種佇列模式（執行、變更時、即時）；另有範本、App Mode（線性表單）、子圖、遮罩編輯器。佇列只重跑圖中有變動的部分。把輸出檔拖回畫布會還原整個工作流程，含種子 | 多數回報問題來自自訂節點（官方排錯第一步是停用全部自訂節點）；PyTorch／CUDA 版本不合 |
| [Comfy Desktop](https://github.com/Comfy-Org/Comfy-Desktop)（約 1k，AGPL-3.0＋商用授權） | Electron＋Vue 3，內附獨立 Python；舊版 Electron App 已於 2026-06-26 封存 | 多個互相隔離的安裝、一鍵更新、快照與回復、匯入可攜版、引導式首次設定 | 安裝精靈顯示可用磁碟空間 | 手動更新可能讓 UI 壞掉，需要重設腳本，而重設會刪掉安裝紀錄 |
| [ComfyUI-Manager](https://github.com/Comfy-Org/ComfyUI-Manager)（約 17.1k，GPL-3.0） | ComfyUI 的擴充管理 | 安裝、更新、停用自訂節點；「安裝工作流程缺少的節點」；模型安裝；快照；`cm-cli`；四級安全等級 | — | 自我更新失敗、SSL 與 git 路徑錯誤、節點衝突 |
| [AUTOMATIC1111 webui](https://github.com/AUTOMATIC1111/stable-diffusion-webui)（約 165k，AGPL-3.0） | **停更**：master 最後 commit 是 2024-07-27；Python／Gradio | txt2img、img2img、inpaint／outpaint、放大、X/Y/Z 比較圖、樣式、LoRA、訓練分頁、模型合併、API、擴充 | 分頁式表單；參數寫進 PNG 區塊或 JPEG EXIF，PNG Info 分頁可還原；進度條加即時預覽 | README 只列 SD 1.x／2.x 時代的模型（SDXL 支援未查證） |
| [Forge](https://github.com/lllyasviel/stable-diffusion-webui-forge)（約 13.2k，AGPL-3.0） | **停更**：最後 commit 2025-06-26；A1111 1.10.1＋Gradio 4 | 加入 Flux NF4／GGUF | 「GPU Weight」滑桿與 swap 方式切換 | GPU Weight 設太高是 Flux 變慢的主因；Flux ControlNet 未實作 |
| [reForge](https://github.com/Panchovix/stable-diffusion-webui-reForge)（約 1.0k） | 活躍；改用衍生自 ComfyUI 的後端與 Gradio 6 | 分頁：txt2media、img2img、影片、音訊、3D、ControlNet；可跑 Wan 2.2 14B、Flux.2 Klein | 動態 VRAM 預設開啟 | 換後端弄壞舊擴充，另留一個舊後端分支 |
| [Forge Neo](https://github.com/Haoming02/sd-webui-forge-classic/tree/neo)（約 2.0k，AGPL-3.0） | 活躍；Gradio 4.40，用 `uv` 安裝 | Wan 2.2 14B、Qwen-Image／Edit、Flux Kontext、Flux.2 Klein、Z-Image | 預設組把 checkpoint、模組與參數一起存 | 維護者明講不處理 AMD GPU、第三方擴充與 StabilityMatrix 安裝的問題 |
| [SD.Next](https://github.com/vladmandic/sdnext)（約 7.4k，Apache-2.0） | 活躍；建在 diffusers 上；後端最廣（CUDA、ROCm、ZLUDA、IPEX、OpenVINO、MPS、CPU） | txt2img、img2img、txt2vid、img2vid、inpaint、ControlNet、IP-Adapter、LoRA、任務佇列、API／CLI、量化與 offload | 有行動版 UI、畫布與圖庫檢視 | — |
| [InvokeAI](https://github.com/invoke-ai/InvokeAI)（約 29.4k，Apache-2.0） | 代管平台已關閉（創始團隊加入 Adobe），開源版由社群維護 | 統一畫布（inpaint、outpaint、區域提示、控制圖層、匯出 PSD）；節點工作流程；Wan 2.2 與 LTX-2 影片；多使用者模式 | 工作流程可包成簡單表單執行；圖庫有看板與提示詞搜尋 | 記憶體不足；Windows 上 NVIDIA 退回系統記憶體造成嚴重變慢；分頁檔耗盡當掉。佇列與 API 未查證 |
| [Fooocus](https://github.com/lllyasviel/Fooocus)（約 54.1k，GPL-3.0） | 只修 bug 的長期支援；只支援 SDXL；README 建議新模型改用 Forge、ComfyUI、SwarmUI | 預設組、樣式、提示詞擴寫、inpaint／outpaint、圖片提示、變化與放大 | 提示詞優先的極簡介面，主打下載後三次點擊內出第一張圖 | README 警告有假冒網站 |
| [SwarmUI](https://github.com/mcmonkeyprojects/SwarmUI)（約 4.9k，MIT） | Beta；C#／.NET 8 伺服器＋JS UI，後端是自動安裝的 ComfyUI | 圖片編輯器、格狀比較、預設組、提示詞語法與自動完成、多 GPU 後端、擴充 | Generate 分頁（表單）與 Comfy Workflow 分頁（原始圖）並存 | Windows 安裝程式有時要跑兩次。歷史與 metadata 細節未查證 |
| [Krita AI Diffusion](https://github.com/Acly/krita-ai-diffusion)（約 11.1k，GPL-3.0） | 活躍；Krita 外掛，後端是 ComfyUI（代管本機安裝、遠端或雲端） | 以選取區做 inpaint／outpaint、即時繪製、綁在圖層上的區域、控制圖層、分塊放大 | 可取消的工作佇列、歷史瀏覽、樣式預設組 | — |
| [Draw Things](https://drawthings.ai/)（[社群 repo](https://github.com/drawthingsai/draw-things-community)） | iPhone、iPad、Mac 原生 Swift App；App 本體閉源 | txt2img、img2vid、無限畫布、裝置上 LoRA 訓練；可把運算轉給另一台 Mac 或 CUDA Linux | 本機免費，另有雲端運算與訂閱 | ControlNet 與腳本支援未查證 |
| [WanGP](https://github.com/deepbeepmeep/WanGP)（原名 Wan2GP，舊網址會轉址）（約 13.3k，自訂社群授權，付費代管或轉售要另談） | 非常活躍；Python（Gradio 未查證） | Wan、LTX、HunyuanVideo、Flux、Qwen Image、Z-Image、TTS 與音樂模型；首尾幀、滑動視窗接續、遮罩編輯；外掛；無頭 CLI、API、MCP | 佇列、LoRA、記憶體 profile | Triton 版本與 GPU 世代不相容；部分功能只有 Windows |
| [FramePack](https://github.com/lllyasviel/FramePack)（約 17.5k，Apache-2.0） | 2025-05 後的活動未查證；Gradio | 只有圖生影片；6 GB VRAM 可做 60 秒、30 fps；模型下載超過 30 GB | 左邊圖片與提示詞，右邊逐段長出的影片、潛空間預覽與每段進度條 | 長片會漂移；早期只出一小段，容易被當成 bug |
| [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp)（約 8.4k，MIT） | 活躍；C/C++，後端含 CPU、CUDA、Vulkan、Metal | SD1.x 到 FLUX.2、Qwen Image、Z-Image、Wan、LTX；GGUF 權重 | 內嵌 Web UI；輸出寫 A1111 風格的 PNG metadata | — |
| [LTX Desktop](https://github.com/Lightricks/LTX-Desktop)（約 2.5k，Apache-2.0） | Beta；Electron＋Python | txt2vid、首尾幀 img2vid、音訊生影片、Retake／Extend、時間軸編輯 | 佇列跨重啟保留；VRAM 低於門檻（Windows fp8 為 9 GiB）時隱藏本機生成功能並改走 API | — |

## 2. 安裝器與啟動器

| 工具 | 做法 | 風險 |
|---|---|---|
| [StabilityMatrix](https://github.com/LykosAI/StabilityMatrix)（約 9.2k，AGPL-3.0 原始碼、執行檔另有 EULA；C#／Avalonia） | 一鍵安裝與更新約 25 個套件；共用模型資料夾；CivitAI／Hugging Face 模型瀏覽器與可續傳下載；內建 Inference UI；輸出同時嵌入 ComfyUI 與 A1111 相容的 metadata | 上游（例如 Forge Neo）不受理由它安裝所產生的問題 |
| [Pinokio](https://github.com/pinokiocomputer/pinokio)（約 8.5k，MIT；Electron 未查證） | 一鍵 JSON 安裝腳本，每個 App 有獨立資料夾與 venv，另有審核過的目錄 | 腳本「可以執行任何東西」；v8.4.1 的 Linux 版曾一啟動就當掉 |

## 3. 開源模型家族與大約 VRAM

圖片的下限多取自 InvokeAI README 的表；其餘是第三方估計。所有數字都高度取決於解析度、量化與 offload，只能當量級參考。

| 家族 | 大約 VRAM | 來源 |
|---|---|---|
| SD 1.5／2.x | 4 GB（有 2 GB 的說法） | InvokeAI、A1111、reForge |
| SDXL | 8 GB（offload 後 4 GB） | InvokeAI、Fooocus |
| SD 3.5 Large | 12–16 GB | 第三方 |
| FLUX.1 | 10 GB（NF4／GGUF 更低） | InvokeAI、Forge |
| FLUX.2 | 8 GB（Klein）到 16–24 GB（dev fp8） | InvokeAI、第三方 |
| Z-Image | 8 GB | InvokeAI |
| Qwen-Image | 量化後 12–16 GB，fp8 約 23 GB | 第三方 |
| HiDream | 沒找到數字 | 未查證 |
| Wan 2.2 5B | 8 GB（ComfyUI offload） | docs.comfy.org |
| Wan 2.1／2.2 14B | 最低 6 GB（InvokeAI）；WanGP 稱部分模型 4 GB | README |
| HunyuanVideo | 經 FramePack 6 GB；原生 24 GB 以上 | FramePack、第三方 |
| LTX-Video／LTX-2 | 舊版 8–12 GB；LTX-2.x 為 9–24 GB 以上 | 第三方、LTX Desktop |
| CogVideoX | 12 GB（2B）、16 GB（5B） | 第三方 |
| Mochi 1 | 12–24 GB（來源不一致） | 第三方 |

## 4. 這一類文件記載的失敗模式

- **原始節點圖嚇跑新手**：所以多數工具另外做一層簡單表單。
- **各工具的 metadata 格式不相容**：輸出檔拖到別的工具還原不了參數。
- **自動記憶體管理的暗坑**：Windows 退回系統記憶體時只是默默變慢；VAE 解碼階段才記憶體不足；使用者自己加的效能旗標反而更糟。
- **擴充生態**：相依衝突是最大的問題來源；擴充可執行任意程式；後端重寫會弄壞擴充。
- **啟動器特有的 bug**：上游拒絕支援，更新壞掉，安裝要重跑。
- **下載量龐大**：30–160 GB，加上需要授權的權重。
- **「本機」工具其實悄悄依賴雲端**。
- **專案停更與分支輪替**：A1111 與 Forge 停更、Fooocus 凍結、Invoke 公司退出。
- **以 NVIDIA 為主**：其他 GPU 常被列為不支援。
- **假冒網站**：Fooocus 與 FramePack 都發過警告。
