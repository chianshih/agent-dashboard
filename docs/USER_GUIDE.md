# Agent Dashboard 快速上手

## 安裝

適用於 **Ubuntu 24.04 LTS（x86-64）**。先安裝並登入 Claude Code 或 Codex。

[下載 .deb 安裝包](https://github.com/chianshih/agent-dashboard/releases/tag/v0.1.0-prototype.2)，雙擊安裝後，從應用程式選單開啟 **Agent Dashboard**，或在終端機輸入 `agent-dashboard`。

## 第一次派工

以下使用新版介面。Prototype 2 的 **Open Main** 叫做 **Open project Main**，自動派工與記憶在 **Project room** 裡。

1. **Agents → Defaults**　選擇帳號可用的模型，按 **Save defaults**。
2. **Projects & decisions → Add project**　選擇可信任的工作目錄。Prototype 2 需要有初始提交的 Git 專案。
3. **Open Main**　告訴 Main 你要的成果，例如「幫我整理這週的 Git 提交，寫成一份 Markdown 週報。」
4. **Missions**　看到 **Unverified request**，請核對任務與驗收條件，再按 **Approve & run** 或 **Reject**。Codex Main、缺少 hook、文字不符及超過 1024 bytes 的提示都需人工核准。衍生的 QA 也可能需要再次核准。
5. 在左側點選任務，查看進度、產出的檔案和審查結果。

Claude Main 只開放 Read、Grep、Glob 和 Dashboard MCP。更新後請結束舊 Main 再 Resume。Dashboard 在專案本機資料庫記錄最新的 Claude Main 提示以核對授權，已派工的引用及範圍會隨歷史保留。完整文字相符仍無法證明任務符合你的意圖。Claude worker 沿用 CLI 權限，若規則拒絕寫入或指令，請查看任務記錄。

派工可能產生模型費用。想逐次確認，可在 **Automation → Dispatch** 選擇 **Require Dashboard review**。

## 工作目錄與 Git（新版原始碼）

在 **Projects & decisions → 選擇專案 → Workspace** 選擇模式，按 **Save workspace**。

- **Folder mode**　直接修改工作目錄，不建立備份。可選 **Git off**，或用 **Choose repo…** 只顯示某個獨立子 repo。
- **Git worktree**　以所選 repo 的最新提交建立隔離工作區。完成後在任務頁按 **Apply to project**，把修改套用到專案（不會提交）。

例如將整個 `Project/` 設為工作目錄，選 Folder mode，再把 Git 指向 `Project/code/`。Agent 仍可讀取旁邊的文件，Git 面板只列出 `code/` 的異動。這不會移除外層 Git 或清除暫存區。

### 產生提交訊息

在 **Git → Changes** 暫存檔案，留空訊息欄，選 **Codex** 或 **Claude**，按 **Generate message**。Dashboard 會記住選擇，將暫存差異的預覽送給模型，並把草稿填入訊息欄。確認或修改後，按 **Commit** 才會在本機提交全部暫存內容。

產生訊息的估算費用會立即計入側欄 **Today**，即使捨棄草稿也會計入。點選金額可查看期間小計與各專案費用。

## 常用操作

| 我想要… | 怎麼做 |
| --- | --- |
| 只討論，先不派工 | 告訴 Main「先討論，不要派工」。 |
| 查看 Claude 和 Codex 的共享進度 | 開啟 **Memory → Memory activity**。 |
| 追問執行任務的 Agent | 審查結束後，若對話仍可恢復，按 **Chat in terminal**。 |
| 自己建立任務 | **Missions → New mission** 填寫指令與驗收條件。儲存後按 **Approve & run** 才會執行。 |
| 修改任務 | 待核准時按 **Edit**。已開始的任務用 **Edit a copy** 建立新任務。 |
| 隱藏分頁 | 按 **−** 或 **×**，保留連線。點左側項目即可顯示。 |
| 卸離 Agent 或任務 | 在分頁或左側項目按右鍵選 **Detach**。執行會繼續，可從 **Workspace → Reattach** 接回。 |
| 任務失敗，想找回檔案 | Git worktree 模式先看 **Recovered files**。檔案尚未驗證，請檢查後再使用。 |
| 任務失敗或逾時 | 在任務頁按 **Resume**，於原工作區接續同一段對話；沒有可接續的對話時，按 **Retry from scratch** 建立新任務並立即執行。只有 Main 審查失敗時，按 **Retry review**。 |
| 把任務成果放進專案 | Git worktree 任務頁按 **Apply to project**。修改會成為未提交的變更；與現有檔案衝突時不會改動任何東西。 |
| 清掉任務的工作區 | 任務頁按 **Delete workspace**，或封存時勾選一併刪除。未套用的修改會消失。移除專案也會刪除其任務工作區。 |

[回報問題或建議](https://github.com/chianshih/agent-dashboard/issues/new/choose) · 公開貼文前請移除金鑰、私人路徑和對話內容。

## 快速切換與通知（新版原始碼）

- **Ctrl+Shift+P** 搜尋專案、Session、Mission，方向鍵選擇，Enter 開啟。**Inbox** 集中顯示待處理和已完成項目，可標成已讀或關閉桌面提示。視窗在背景時使用 Ubuntu 的 `notify-send`，通知的開啟動作由桌面環境支援。
- 在終端按 **Ctrl+Shift+F** 搜尋捲動記錄，Enter 往後、Shift+Enter 往前、Esc 關閉。拖入檔案只貼上引號包住的路徑，請自行確認後送出。
- 在 Session 上按右鍵可置頂、換色或開啟工作目錄。名稱從右側 Session name 修改。**VS Code** 需要 PATH 中有 `code`。
- Claude 新啟動的對話使用狀態 hook。原有對話及 Codex 仍可用終端畫面判斷，可能誤判。Mission 的工具步驟顯示於左側。

## 檔案與審查（新版原始碼）

- 在 Session 工具列或 Mission 頁按 **Files**。上方顯示實際目錄。Folder 模式直接修改原檔，隔離任務則留在 worktree，仍須按 **Apply to project** 才會套回專案。
- 在左側切換目錄或篩選檔名。**Preview** 可看程式碼行號、語法高亮與搜尋結果，**Edit** 修改原始碼，**Save** 或 **Ctrl+S** 儲存。若磁碟內容已變更，請先複製編輯內容，再按 **Reload** 確認捨棄舊稿。執行或審查中的 Mission 在此頁只能預覽。
- Markdown 和 Mermaid 可用 **Live** 邊寫邊看。支援 Markdown 內的 mermaid 程式碼區塊、獨立 .mmd、.mermaid、PNG、JPEG、WebP、GIF、AVIF 和 PDF。Markdown 不執行 HTML、不載入外部圖片。限 UTF-8 文字 1 MiB、圖片與 PDF 16 MiB。超過 15 萬字元停用語法高亮，30 萬字元以上的 Markdown 顯示原文。資料夾上限一萬筆，不列出符號連結和 .git。
- 在 **Git** 或 Mission 的 **Worktree changes** 選檔，按 **Side by side** 對照前後版本，或保留 **Unified**。點選程式碼行可留言。**Copy feedback** 複製內容，**Draft in session** 帶入檔名、行號與片段。Git 使用目前 Session，Mission 使用原生對話，無法恢復時只提供複製。
- 草稿只留在視窗記憶體中。核對對話和提示文字後，按 **Paste without sending** 貼入終端，再自行送出。切換檔案前請先複製或轉出留言。

## 專案記憶與舊筆記

已登錄的專案可在 **Memory** 搜尋、篩選與批次核准或拒絕提案，尚未設定 Main 也能使用。已核准的記憶可以退役。Main 結案時，成功任務中明確提出的記憶會標示 `main-review`。請從來源任務核對證據。

啟用 Memory 匯出後，Dashboard 會在專案的 `.agent-dashboard/` 備份原本的 MEMORY、DECISIONS、STATUS Markdown 為 `*.md.legacy`，一次匯入為待審核資料，並從 SQLite 產生唯讀 Markdown。匯出包含待審核內容。提交專案前請檢查這些檔案是否含有私密資料。若備份衝突或出現疑似密鑰，請先保存並檢查原檔，再從 Memory 重試。

## CLI 相容性、可靠度與計價

- **Agent settings → CLI compatibility** 會列出 Claude Code 和 Codex 版本、未測版本或說明中缺少的選項。檢查只讀取版本和說明，無法確認登入、模型額度或寫入權限。runner 若查不到 schema 選項，會靠提示要求 JSON，再驗證輸出。
- **Projects & decisions → Automation → Mission reliability** 按角色、provider 和設定的模型分組。展開或按 **Refresh** 重新統計。分母是目前已完成、被阻擋、失敗或中斷的任務，包含封存項目。重試副本另計一筆，Resume 更新原任務。平均時間只計有記錄的 CLI 呼叫，包含主審查和修復，排隊時間不計。事件計數可重疊。
- 任務頁的 **Recorded calls** 僅加總 Claude CLI 回報的金額，包含 worker 與 Main 審查。沒有金額的呼叫顯示 **Unpriced**。舊任務缺少的新欄位不回填。這是任務明細，請勿直接加到每日費用以免重複計算。
- 每日費用使用專案內的 `src-tauri/src/cost/pricing.json`。可將相同格式的檔案放到 `$XDG_DATA_HOME/agent-dashboard/pricing.json`（預設 `~/.local/share/agent-dashboard/pricing.json`），只列要覆寫的完整模型項目，重啟後生效。保留 `updated` 日期，單位為每百萬 token 的美元。輸入、快取讀取、短期寫入、一小時寫入及輸出依序對應 `input`、`read`、`write`、`hour`、`output`。`max_input` 可限制適用範圍。未知 Claude 模型維持未計價，Codex 對話未納入每日估算。Git 草稿沿用既有的計價範圍。
