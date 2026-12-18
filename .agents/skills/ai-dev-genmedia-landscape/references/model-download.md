# 從 Hugging Face 下載模型：機制與既有工具的下載體驗

> 調研日：2026-12-18，對照當日的官方文件（`huggingface_hub` 文件為 v2.8.0）。標「未查證」者當日沒有在原始來源確認，引用前要重查；指令與參數以官方文件為準。
> 這份只描述機制與別人怎麼做；本專案的規則仍以 [ai-dev-pipeline](../../ai-dev-pipeline/SKILL.md) 為準。**不要把任何 token 或金鑰寫進檔案、指令範例或 log。**

## 1. 指令與 Python API

- CLI 是 `hf`。`huggingface-cli` 已在 `huggingface_hub` 1.0 移除（[遷移指南](https://huggingface.co/docs/huggingface_hub/concepts/migration)）。
- 下載：`hf download <repo> [檔案…]`，常用選項 `--include`、`--exclude`、`--revision`、`--local-dir`、`--cache-dir`、`--repo-type`、`--token`、`--quiet`、`--dry-run`（[CLI 指南](https://huggingface.co/docs/huggingface_hub/guides/cli)）。
- 登入：`hf auth login`、`hf auth whoami`、`hf auth logout`。
- `--dry-run`（Python 為 `dry_run=True`）會列出每個檔案、大小、是否已在快取，是內建的下載前檢查（[下載指南](https://huggingface.co/docs/huggingface_hub/guides/download)）。
- Python：`hf_hub_download(repo_id, filename, …)` 下載單檔；`snapshot_download(repo_id, …)` 下載整個 repo，可用 `allow_patterns`、`ignore_patterns`（glob）篩檔，`max_workers` 預設 8（[參考](https://huggingface.co/docs/huggingface_hub/package_reference/file_download)）。
- 兩者共同的重要參數：`revision`、`cache_dir`、`local_dir`、`token`、`local_files_only`、`endpoint`、`force_download`。
- 已移除或被忽略的參數：`resume_download`（現在一律盡量續傳）、`local_dir_use_symlinks`、逐次呼叫的 `proxies`。
- `tqdm_class` 是進度回呼的入口，但在 `snapshot_download` 裡不會傳給個別檔案的下載。
- 文件沒有暫停或取消的 API。常見做法是結束工作行程、靠 `.incomplete` 檔續傳（未查證）。

## 2. 快取與 `local_dir`

- 預設快取在 `~/.cache/huggingface/hub`，每個 repo 一個 `models--組織--名稱/`，底下有 `blobs`、`refs`、`snapshots`。blob 以 etag 命名，snapshot 是指向 blob 的相對符號連結（[快取指南](https://huggingface.co/docs/huggingface_hub/guides/manage-cache)）。
- **Windows 沒開開發人員模式或不是系統管理員時進入降級模式**：真實檔案直接寫進 `snapshots/`，沒有 blob 去重，不同 revision 會重複存。`HF_HUB_DISABLE_SYMLINKS_WARNING` 只是隱藏警告。
- `local_dir` 會照 repo 結構寫真實檔案、不用符號連結、繞過快取，metadata 放在 `<local_dir>/.cache/huggingface/`。文件說它不如主快取穩健。
- 快取指令：`hf cache ls`（可篩大小與最後存取時間）、`hf cache rm`、`hf cache prune`（清掉脫離的 revision 與殘留的 `.incomplete`）、`hf cache verify`（對 Hub 驗 checksum）。
- 離線時 `snapshot_download` 現在會丟 `IncompleteSnapshotError`，不再默默回傳不完整的資料夾。

## 3. 完整性與儲存後端

- ETag 是 git SHA-1；LFS 檔是 SHA-256。
- Hub 已全面改用 Xet 儲存後端，`hf_xet` 預設安裝；`hf_transfer` 已棄用且無法使用。要加速設 `HF_XET_HIGH_PERFORMANCE=1`，要退回設 `HF_HUB_DISABLE_XET=1`。
- Xet 的 repo 仍提供 LFS 指標檔，舊用戶端與一般 HTTP 下載仍可用（[說明](https://huggingface.co/docs/hub/xet/legacy-git-lfs)）。

## 4. 認證與需授權的模型

- Token 類型：fine-grained（建議，一個 App 一個）、`read`、`write`。一年沒用會過期（[說明](https://huggingface.co/docs/hub/security-tokens)）。
- Fine-grained token 要勾「讀取公開的 gated repo」權限才下載得了需授權的模型。
- **授權只能在瀏覽器的模型頁面接受**，可能是自動或人工核准，作者可撤銷；接受時預設會分享使用者名稱與 email（[說明](https://huggingface.co/docs/hub/models-gated)）。
- 錯誤對照：
  - `GatedRepoError`（403）：已登入但還沒被核准。
  - `RepositoryNotFoundError`（401）：私有或不存在的 repo，兩者看起來一樣。
  - 未登入抓需授權模型的檔案：調研時觀察到 401。
  - 402：流量額度用完；429：速率限制。
- 下載前可用 `auth_check(repo_id)` 檢查權限；公開的 `/api/models/<id>` 不需登入就回傳 `gated` 欄位（`"auto"`、`"manual"` 或 `false`）。

## 5. 環境變數、鏡像與代理

- 路徑與認證：`HF_HOME`、`HF_HUB_CACHE`、`HF_XET_CACHE`、`HF_TOKEN`、`HF_TOKEN_PATH`。
- 行為：`HF_HUB_OFFLINE`、`HF_HUB_ETAG_TIMEOUT` 與 `HF_HUB_DOWNLOAD_TIMEOUT`（預設都是 10 秒）、`HF_HUB_DISABLE_PROGRESS_BARS`、`HF_HUB_DISABLE_TELEMETRY`（[參考](https://huggingface.co/docs/huggingface_hub/package_reference/environment_variables)）。
- 所有變數都在 import 時讀取，執行中改了不會生效。
- `HF_DEBUG` 會把每個請求記成 cURL 指令，有洩漏 token 的風險（token 是否被遮蔽未查證）。
- `HF_ENDPOINT` 可指向鏡像，例如 [hf-mirror.com](https://hf-mirror.com/)。該鏡像沒有登入功能，token 仍要在 huggingface.co 建；Xet 在鏡像上可能回 404，解法是 `HF_HUB_DISABLE_XET=1`。
- 代理：`HTTP_PROXY`／`HTTPS_PROXY`。

## 6. 速率限制與列檔 API

- 每 5 分鐘的限制：匿名每個 IP 500 次 API、3,000 次檔案解析；免費帳號 1,000／5,000；PRO 2,500／12,000。另有流量額度（[說明](https://huggingface.co/docs/hub/rate-limits)）。
- 列出檔案與大小：`GET /api/models/{id}/tree/{rev}?recursive=true`，回傳每個檔案的 `path`、`size`，LFS 檔另有 `lfs.oid`（SHA-256）。Python 對應的 `model_info(files_metadata=True)`、`list_repo_tree` 簽名未查證。

## 7. 檔案格式

- **Diffusers 資料夾格式**：`model_index.json` 加 `transformer` 或 `unet`、`vae`、`text_encoder`、`scheduler` 等子資料夾。
- **單檔格式**：一個 `.safetensors`（或 `.ckpt`）。
- **GGUF**：量化權重，逐元件載入，不是整個 pipeline。
- 新一代模型把文字編碼器與 VAE 分開發布。FLUX.1-dev 的 repo 含歷史共佔 69.5 GB、目前 `main` 的檔案樹約 57.9 GB，其中 transformer 是 23.8 GB，所以**一定要篩檔，不要整包下載**。
- Pickle 格式（`.ckpt`、`.bin`、`.pt`）載入時可執行任意程式。Hub 有 ClamAV 與 pickle 匯入掃描，但自己說不是百分之百可靠（[說明](https://huggingface.co/docs/hub/security-pickle)）。

## 8. 既有工具怎麼設計下載體驗

| 工具 | 模型放哪、能否共用 | 選模型與下載 | 認證、驗證與失敗處理 |
|---|---|---|---|
| [ComfyUI](https://docs.comfy.org/development/core-concepts/models) | `ComfyUI/models/<類型>/`；`extra_model_paths.yaml` 對應外部資料夾 | 範本缺模型時跳對話框，每個檔案給「下載」或「複製網址」 | 下載在瀏覽器端進行，遠端主機時檔案會落在用戶端機器上 |
| [ComfyUI-Manager](https://github.com/Comfy-Org/ComfyUI-Manager) | 依 `extra_model_paths.yaml` | 精選的模型清單 | 清單外的非 safetensors 檔預設被擋；遵守 `HF_ENDPOINT` |
| [Comfy Desktop](https://docs.comfy.org/installation/desktop/windows) | 共用資料夾，可在儲存設定加其他資料夾 | 安裝時顯示可用空間，不足會警告 | 安裝時提供中國鏡像選項 |
| [StabilityMatrix](https://docs.lykos.ai/stability-matrix/advanced/shared-folders.html) | `<Data>/Models/<類別>`；每個套件可選符號連結、設定檔對應或不共用 | Civitai 與 Hugging Face 模型瀏覽器，依類型自動分到資料夾，抓 metadata 與預覽圖 | 暫停與續傳跨 App 重啟保留。經連結刪除會讓所有套件都失去該檔 |
| [InvokeAI](https://invoke.ai/users-guide/models/introduction/) | 模型資料夾；「就地安裝」只登記外部檔案、不複製 | 一個輸入框接受網址、repo id、本機路徑或掃描資料夾；入門套組會把相依的 VAE 與編碼器一起排入佇列 | 佇列可暫停、續傳、重試、取消；缺認證時提示「加入 token」；雜湊與 pickle 掃描；可設下載代理 |
| [SwarmUI](https://github.com/mcmonkeyprojects/SwarmUI/blob/master/docs/Model%20Support.md) | `Models/` 下分類型 | 依架構自動下載需要的 VAE 與文字編碼器 | 下載器只接受 `.safetensors` 與 `.gguf`（部分未查證） |
| [SD.Next](https://vladmandic.github.io/sdnext-docs/HuggingFace/) | Diffusers 資料夾當成 Hugging Face 快取目錄 | 在模型下拉選單直接輸入 repo id | 手動放的資料夾必須保留模型名稱，否則載入器判斷錯誤 |
| [Fooocus](https://github.com/lllyasviel/Fooocus) | `models/checkpoints`，可在設定檔改路徑 | 預設組在首次啟動自動下載 | 有 `--hf-mirror`；檔案損毀只會以載入錯誤出現，要使用者自己重下 |
| [WanGP](https://github.com/deepbeepmeep/WanGP)（原名 Wan2GP） | 可設額外資料夾 | 依硬體挑量化版本 | `--offline` 會報告缺哪些檔。續傳未查證 |
| [LM Studio](https://lmstudio.ai/docs/app/basics/download-model) | 模型目錄可改 | 以關鍵字、`user/model` 或貼上網址搜尋；量化版本下拉選單標出適合本機硬體的推薦項（未查證） | 續傳與代理未查證 |
| [Ollama](https://docs.ollama.com/faq) | macOS 為 `~/.ollama/models`（其他平台路徑不同），可用 `OLLAMA_MODELS` 改 | `ollama run hf.co/<repo>:<量化>`（連結的 FAQ 沒有這個語法，未查證） | `ollama ps` 顯示 CPU 與 GPU 的分配 |
| [Civitai API](https://developer.civitai.com/site/reference) | — | 另一個主要來源，可依模型、版本或檔案雜湊查詢 | 需認證的端點沒有 token 回 401。雜湊欄位細節未查證 |

圖片工具的文件裡，沒有一個描述「下載前顯示這個模型我的 VRAM 跑不跑得動」；只有 WanGP 會依硬體挑版本（LM Studio 的硬體推薦未查證）。Pinokio 與 Draw Things 的下載細節當日未查證。

## 9. 設計模型下載功能時值得參考的做法

1. **下載前清單**：先用列檔 API 或 dry-run 顯示每個檔案與總大小、哪些已經有、目標磁碟剩多少。
2. **只下載需要的**：用篩選樣式與每個模型的檔案配方，不要整包抓。
3. **相依一起排**：主模型加 VAE、文字編碼器當成一組。
4. **一個輸入框**：接受 repo id、網址、本機路徑或掃描資料夾。
5. **版本選擇加硬體適配提示**：列出 fp16／fp8／GGUF 量化，標出適合偵測到的 VRAM 與 RAM 的那個。
6. **可保存的佇列**：暫停、續傳、重試、取消都能跨重啟，丟棄未完成資料前先確認。
7. **需授權模型的流程**：先查 `gated` 與權限；401 對應「加入 token」，403 對應「到瀏覽器接受授權」，並附模型頁連結。
8. **Token 衛生**：用 fine-grained 唯讀 token，放作業系統的金鑰儲存區，不進網址、不進 log，不開 `HF_DEBUG`。
9. **Windows 的儲存策略**：不要依賴符號連結；用 `local_dir` 或 App 自管的模型庫，共用靠「就地登記」與設定檔對應，不靠複製。
10. **下載後驗證**：把 SHA-256 和列檔 API 的 `lfs.oid` 比對，並把雜湊當成模型的身分。
11. **預設只收 safetensors 與 GGUF**：pickle 格式要明確的進階選項才放行。
12. **網路設定**：提供端點／鏡像、代理、關閉 Xet 的退路，並把 10 秒的預設逾時調高。
13. **磁碟管理檢視**：每個模型的大小、最後使用時間、刪除、清掉殘檔。
14. **離線模式**：先說缺哪些檔，不要生成到一半才失敗。

## 10. 這一類文件記載的失敗模式

- **重複存好幾 GB**：Windows 無符號連結的快取模式；匯入時用複製而不是搬移；同一個檔同時在快取與 App 資料夾。
- **共用連結的危險**：經連結刪除等於全部刪除；Linux 建的符號連結在 Windows 經 NAS 走不通。
- **默默留下不完整或損毀的檔**：殘留的 `.incomplete`、載入時才報錯。
- **401／403 混淆**：私有 repo 看起來像不存在；已登入未核准是 403；token 少了讀取 gated 的權限；鏡像沒有登入功能。
- **Token 外洩**：出現在命令列與 shell 歷史、`HF_DEBUG` 的 log、設定檔。
- **鏡像與代理出錯**：鏡像上 Xet 回 404；慢速連線撞上 10 秒逾時。
- **速率與流量限制**：匿名使用者依 IP 計，容易撞 429。
- **存錯地方**：瀏覽器端下載把檔案存到用戶端而不是伺服器。
- **路徑長度**：Windows 260 字元限制遇上很深的 `snapshots/<雜湊>/…` 路徑（`huggingface_hub` 的處理方式未查證）。
- **解壓時磁碟不足**。
