# Agent Dashboard Harness 改善計畫（交接文件）

最後更新：2026-12-31 ｜ 分支：`harness-reliability` ｜ 撰寫者：Claude（Fable 5.2，主 session）

這份文件讓接手的人或 model 不需要原對話就能繼續。內容分成：現況、背景證據、工作約定、已定案與待定決策、六個階段的詳細規格、驗證方式、風險與附錄。

**閱讀提示**：標示「已驗證」的是實際跑過或讀過程式碼確認的事實；「未驗證」是推論或只看過文件；「建議」是尚未實作的設計。行號以 2026-12-31 的工作區為準，`src-tauri/src/room/mod.rs` 和 `runner.rs` 在第 1 階段改動很大，引用時以函式名稱為主。

---

## 0. 現況速覽

| 階段 | 內容 | 狀態 |
| --- | --- | --- |
| 1 | 派工迴圈可靠度：結構化輸出、容錯解析、timeout、Resume / Retry | **完成**，已 commit（`1233b88`）。兩輪 Opus review 通過；只用 mock CLI 驗證 |
| 2 | 成果可用：套用回專案、worktree 清理、派工前檢查 | 下一個要做 |
| 3 | 狀態偵測改用 hook、桌面通知、英文用語統一 | 未開始 |
| 4 | Memory 收斂成 SQLite 單一來源 | 未開始 |
| 5 | 權限與安全：Main 白名單、可驗證的授權、Claude worker 權限 | 未開始；有一題待使用者決定 |
| 6 | 工程面：CI、CLI 相容性檢查、成功率指標、價格表、AGENTS.md | 未開始 |

**接手後的第一件事**（依序）：

1. 用 `git log --oneline` 和 `git status` 確認目前在哪個階段。工作區裡未提交的 `cost`、`git/message`、`DailyCost`、`GitPanel`、`desktop_smoke`、`USER_GUIDE` 改動是使用者自己的，不要 commit（見 §2.2）。
2. 重跑 §4 的驗證指令，確認基準線是綠的。
3. 從狀態表中「下一個要做」的階段開始，照 §2.1 的流程進行。

---

## 1. 背景與證據

### 1.1 專案是什麼

Agent Dashboard 是 Ubuntu 桌面 App（Tauri 2；Rust 後端在 `src-tauri/src`，React/TS 前端在 `src`），用來管理 Claude Code 與 Codex CLI。核心流程：

- 使用者在 **Main**（一個互動式 CLI 分頁）討論需求。
- Main 透過 Dashboard 提供的 MCP 工具 `delegate` 派工，產生一筆 **mission**（資料庫裡叫 `work`，程式裡也叫 job / handoff）。
- runner（同一個執行檔的 `--room-run` 模式）啟動 `claude -p` 或 `codex exec` 執行 mission，要求回傳一個 JSON 結果。
- Main 再以一次無工具的 CLI 呼叫 review 結果，決定結案、要求人決策，或追加 review / qa。

架構細節見附錄 A。

### 1.2 為什麼要做這個計畫

2026-12-31 讀完程式碼並唯讀檢查本機資料（`~/.local/share/agent-dashboard/`）後的發現：

**派工可靠度**（已驗證，來自 room 6 的 `work` 表）：3 個 mission，0 個成功。

| Mission | 結果 | 原因 |
| --- | --- | --- |
| report | failed | `Native CLI returned invalid structured output`（回覆不是合法 JSON） |
| coding | blocked | worktree 裡沒有 `AITeam/`（子 repo 不在 worktree）；之後 Main review 回傳 `invalid type: sequence, expected a string`（把 `options` 回成陣列） |
| coding | failed | `exit status: 124`，撞到寫死的 `timeout 600s` |

**Memory**（已驗證）：三個 room 共 4 筆 memory，全部是 `proposed`，0 筆 verified。這個 repo 自己的 `.agent-dashboard/{MEMORY,STATUS,DECISIONS}.md` 只有標題（10 到 13 bytes）。

**磁碟**（已驗證）：程式裡沒有任何 `git worktree remove`；room 6 三個 mission 的 worktree 共 71 MB。

**其他發現**見各階段的「問題」小節。

---

## 2. 工作約定

### 2.1 分工（使用者指定）

使用者原話：「照這順序全做 sonnet coding, opus review, opus無法解決的problem solving你來做, 大方向決策跟我討論 effort auto」。

- **Sonnet** 子代理負責寫程式。
- **Opus** 子代理負責獨立 review 該階段的 diff。給它程式碼和意圖，不要給結論。
- **主 session** 負責設計規格、整合、裁決 review 意見，以及 Opus 解決不了的問題。
- **大方向決策**（安全姿態、移除功能、UX 方向）先問使用者。
- 子代理的 effort 不指定（auto）。
- 同一個工作區一次只跑一個階段，避免衝突。

每個階段的流程：寫規格 → Sonnet 實作 → 主 session 重跑測試 → Opus review → Sonnet 修正 → Opus 複審修正 → commit。

### 2.2 Git 約定（使用者已決定）

- 在分支 `harness-reliability` 上，每個階段通過 review 與測試後 commit 一次。
- 不 push。
- **不替使用者 commit 他原有的未提交改動**。開始時工作區就有這些未提交改動：`docs/USER_GUIDE.md`、`src-tauri/src/cost.rs`、`src-tauri/src/git/message.rs`、`src/DailyCost.tsx`、`src/GitPanel.tsx`、`tests/desktop_smoke.js`、`tests/desktop_smoke.sh`，以及未追蹤的 `src-tauri/src/cost/`。
- 階段改動與使用者改動落在同一個檔案時，只 stage 該階段的 hunk：把該階段的 hunk 存成 patch 後用 `git apply --cached`，或用 `git add -p`。第 1 階段就是這樣處理 `docs/USER_GUIDE.md`（只加了表格的一列「任務失敗或逾時」）。
- commit 前確認 staged 的內容單獨可以建置：`git checkout-index -a --prefix=<暫存目錄>/` 匯出 index，在暫存目錄建立指向 repo `dist/` 的連結，再以 `CARGO_TARGET_DIR=<repo>/src-tauri/target cargo test --offline --manifest-path <暫存目錄>/src-tauri/Cargo.toml` 測試。第 1 階段這樣跑是 59 個通過（比工作區少 2 個，那 2 個屬於使用者未提交的 cost 改動）。
- commit 訊息用簡短祈使句（例如 `Make mission dispatch resilient to bad output and timeouts`）。

### 2.3 使用者的全域規則（摘自 `~/.claude/CLAUDE.md`）

- PoC 優先：能動、可快速迭代、技術正確、容易除錯、可重現。
- 先看 repo、先跑最小的現有範例，再動不熟的程式。
- 區分環境問題與程式邏輯問題；一次改一個變數；保留診斷證據。
- 優先用官方 API、既有專案結構、最少依賴；先用命令列驗證再做 UI。
- AI 相關工作要記錄確切的 model、版本、runtime、輸入、量測方法；不要只憑合成測試宣稱可行。
- 不替換使用者的架構、不擴大範圍，除非被要求。
- **主機**：未經明確授權，不安裝系統套件、不改驅動或開機設定。
- 檢查第二次需要時，把它寫成專案裡的 script。

### 2.4 環境陷阱

- **GateGuard hook**（ECC plugin）：每個 session 第一次 Bash、每個檔案第一次 Edit/Write、以及含 `rm -rf` 等的指令都會被擋一次，要求「present facts」。照它列的項目用文字說明後重試同一個呼叫即可。子代理也會遇到，要在 brief 裡先講。
- **`AGENTS.md` 過時**：它說這個 repo 只有研究文件、沒有原始碼。它被 `.git/info/exclude` 排除（只存在本機，不在 Git 裡），但會被載入成 agent 指示。brief 裡要叫子代理忽略它。第 6 階段會重寫。
- **不要跑會計費的測試**：`cargo test -- --ignored` 會呼叫真實模型。子代理不得自行呼叫真實的 `claude` / `codex` 模型；`--help` 可以。需要實測 CLI 行為時，Sonnet 在第 1 階段用過「本機假 model endpoint ＋ 隔離的 HOME」的做法，沒有費用。
- **沒有 crate 依賴的習慣**：SQLite 是在 `room/db.rs` 手寫 FFI，沒有 `libc`、`rusqlite`。建置用 `cargo build --offline`，新增 crate 可能因離線快取沒有而失敗。新增依賴前要先問。
- **暫存區是暫時的**：`/tmp/claude-1000/s/840109611743/scratchpad/` 下的 `base1/`（第 1 階段前的快照）、`stage1.patch`、`stage1-fixes.patch`、`probe/`、`review1/repro.py` 可能在重開機後消失，不要依賴。
- **`sqlite3` 指令列工具沒裝**：要查本機資料庫用 `python3` 的 `sqlite3` 模組，以唯讀 URI 開啟（`file:...?mode=ro`）。
- **桌面測試**：`tests/desktop_smoke.sh` 需要桌面 session，子代理不要跑。UI 改動目前都沒有在實際畫面上驗證過。

---

## 3. 決策紀錄

### 3.1 使用者已決定（2026-12-31）

| 題目 | 決定 | 影響階段 |
| --- | --- | --- |
| 執行範圍 | 六個階段照順序全做 | 全部 |
| 提交方式 | 分支上每階段一個 commit，不 push | 全部 |
| 套用 worktree 成果 | 套用為未提交變更（不 commit） | 2 |
| 介面語言 | 維持英文，只統一用語（不做 i18n、不翻繁中） | 3 |
| Memory 方向 | SQLite 為唯一來源；拿掉 Stop hook；Markdown 改為匯出 | 4 |

### 3.2 主 session 已決定的設計細節（可被使用者推翻）

- 第 1 階段：15 分鐘 idle 上限維持；不為不認得 schema flag 的舊 CLI 做退路（留給第 6 階段的相容性檢查處理）。
- 第 1 階段：Retry from scratch 不沿用原本的聊天授權（安全的方向）。
- 接受的殘留風險見 §5.1.5。

### 3.3 待使用者決定

1. **（第 5 階段開始前必問）Claude coding worker 的權限模式**。現況是 `claude -p` 不帶 `--permission-mode`，能不能寫檔和跑指令取決於每個人的全域設定。選項見 §5.5.3。
2. **（第 2 階段，建議確認）是否做「每個專案的 setup 指令」**：建立 worktree 後自動跑使用者設定的指令（例如 `npm ci`）。這會讓 Dashboard 自動執行指令，屬於行為擴張。
3. **（第 4 階段，建議確認）Main review 結案時自動把該 mission 的 memory 標成 verified**。這改變了「verified」的信任含義（從「人確認過」變成「人或 Main 確認過」）。
4. **（第 3 階段，建議確認）次要 UI 項目的範圍**：輪詢改事件、首次使用檢查清單、拆分 `main.tsx`。使用者同意的排序只明列「Hook 狀態偵測和桌面通知」，這三項來自同一份檢討但沒有被單獨確認。
5. **（第 3 / 6 階段）新增依賴**：桌面通知若用 `tauri-plugin-notification`、前端單元測試若用 `vitest`，都是新依賴。§5.3 與 §5.6 有不加依賴的替代方案。

### 3.4 明確不做（目前）

- zh-TW 介面或 i18n 機制（使用者選擇只統一英文用語）。
- 跨專案或使用者層級的 memory。
- 把手寫 SQLite FFI 換成 `rusqlite`。
- command palette。

---

## 4. 驗證指令

從 repo 根目錄執行：

```sh
cargo test --offline --manifest-path src-tauri/Cargo.toml   # 不要加 --ignored
npx tsc --noEmit
cargo build --offline --manifest-path src-tauri/Cargo.toml
python3 tests/project_room_smoke.py                         # 需要上一步建好的 binary；用 mock CLI
```

| 時間點 | `cargo test` | `tsc` | room smoke |
| --- | --- | --- | --- |
| 第 1 階段前（基準線） | 44 通過、6 ignored | 通過 | 未跑 |
| 第 1 階段第一輪 | 51 通過、6 ignored | 通過 | 通過（Sonnet 與 Opus 各自回報） |
| 第 1 階段修正後 | 60 通過、6 ignored | 通過 | 通過（Sonnet 回報） |
| 第 1 階段 commit 時（`1233b88`） | 61 通過、6 ignored | 通過 | 通過（主 session 重跑確認） |

`bash tests/desktop_smoke.sh` 需要桌面 session，整個計畫到目前為止都沒跑過。**每個階段 commit 前，建議請使用者在桌面上跑一次**，特別是第 3 階段（會改 UI 字串，而 `tests/desktop_smoke.js` 會比對 UI 文字）。

---

## 5. 各階段規格

### 5.1 第 1 階段：派工迴圈可靠度（完成，commit `1233b88`）

#### 5.1.1 做了什麼

**結構化輸出**（`runner.rs` 的 `WORKER_SCHEMA`、`REVIEW_SCHEMA`、`result_text`）

- Claude：加 `--json-schema <schema>`。`result` 事件會帶 `structured_output` 物件，優先採用，否則退回 `result` 文字。
- Codex：加 `--output-schema <FILE>`，schema 寫到 room 資料目錄的檔案；最終訊息仍由 `--output-last-message` 取得。
- Worker 結果欄位：`outcome`（completed / blocked / decision）、`summary`、`evidence`、`question`。
- Main review 欄位：`action`（close / request_decision / follow_up）、`summary`、`options`、`follow_up`（物件或 null）。
- prompt 裡仍保留 JSON 規則的文字（`RESULT_RULES`），因為 mock CLI 和舊 CLI 不理會 flag。

**容錯解析**（`first_object`、`parse`、`options_text`）

- 接受 JSON 前後有說明文字：抽出第一個平衡的 `{...}`。
- `options` 接受字串、陣列、物件（非字串會序列化）；`follow_up: null` 可接受。
- 拿掉 `deny_unknown_fields`；列舉值與長度上限檢查都保留。

**修復重試**

- Worker 回覆不合法且有存到原生 session ID 時，以 resume 該 session 的方式再問一次，只要求回 JSON。
- Main review 不合法時，原樣重跑一次。
- 空回覆或超過 16 KiB 的回覆也會走修復。

**Timeout**（`limits`、`IDLE_LIMIT`、`KILL_GRACE`）

- 各角色總上限：coding / qa 3600 秒，review 1800 秒，research / report / simple 1200 秒，Main 的規劃或 review 呼叫 600 秒。仍用 `timeout --kill-after=10s` 包裝。
- Idle watchdog：900 秒沒有 stdout 行就對 `timeout` 包裝行程送 SIGTERM（不直接 SIGKILL，避免留下孤兒 CLI）。`type:"error"` 的事件不算活動。
- 失敗訊息可讀：超時與 idle 各有說明，並提示工作區保留、可以 Resume。
- `agents.rs` 裡舊 handoff relay 的 `600s` 沒動。

**Resume 與 Retry**（`mod.rs` 的 `resumable`、`approve_work`、`ui()` 的 `"resume"` 與 `"retry"`；`runner.rs` 的 `execute`）

- `work` 表新增 `resume` 欄位；遷移 `user_version` 3 → 4。
- **Resume**：只在 `failed` / `interrupted`、工作區還在、有原生 session（Claude 還要有 transcript）時允許。通過容量檢查（`ready()`）與 Folder 模式單一寫入者檢查（`one_folder_writer`）。不建立新 worktree、不改 `base`、不再扣授權額度。會取消封存、清掉舊 summary、把舊 log 輪替成 `.log.prev`。
- **Retry from scratch**：`failed` / `interrupted` / `blocked` 時建立一份新的 mission 並立刻啟動（點擊即核准）；保留原本的 `risk`，標記為 `created_in_dashboard`。
- **Retry review**：`review_failed`，或 worker 已有結果但在 Main review 期間中斷時，只重跑 review。
- `job` 動作回傳 `can_resume`；UI 在 `src/Mission.tsx` 顯示 Resume、Retry from scratch、Retry review。

**行程安全**（第一輪 review 後加的）

- `die_with_parent`：`pre_exec` 裡呼叫 `prctl(PR_SET_PDEATHSIG, SIGTERM)`，runner 死掉時 CLI 跟著結束。`prctl` 以手寫 `extern "C"` 宣告。
- `{id}.pid` 記錄包裝行程 pid；Resume（以及 Folder 模式的 Retry from scratch）在該 pid 還是活著的 `timeout` 時拒絕。
- Resume 在該 mission 的 chat tmux session（`dashboard-<job id>`）存在時拒絕。
- CLI 結束後對包裝行程的 process group 送 SIGTERM，清掉殘留背景行程。

#### 5.1.2 已驗證的 CLI 事實

- Claude Code 2.1.358：`--json-schema` 搭配 `-p --output-format stream-json --verbose`，`result` 事件帶 `structured_output`。主 session 用一次真實 haiku 呼叫確認（約 $0.001）。
- Sonnet 用假 endpoint 確認（非真實模型）：Claude 在 `--tools ""`、plan 模式、`--resume` 下都回傳 `structured_output` 且 session ID 不變；Codex 0.180.0 的 `exec --sandbox X resume <id>` 會套用新的 sandbox、保留 thread ID、支援 `--output-schema` 和 `--output-last-message`。
- `codex exec resume` 不接受 `--sandbox`（要放在 `resume` 前面）和 `--no-subagents`（會報錯，所以 resume 時省略）。
- Opus 確認：`exec --sandbox read-only resume <id>` 即使原 thread 是 workspace-write 也會是唯讀；thread 不存在時會報錯，不會開新 session。

#### 5.1.3 第一輪 Opus review 的 8 項發現（都已修）

1. 高：runner 被殺後 CLI 還活著，Resume 會造成兩個寫入者（已重現）→ `die_with_parent` ＋ pid 檔檢查。
2. 高：chat 開著時仍可 Resume → 拒絕。
3. 中高：Resume 已封存的 mission 可能卡死專案 → 自動取消封存。
4. 中：殘留背景行程佔住 pipe，job 停在 running（已重現）→ 清 process group。
5. 中低：log 96 KiB 終身上限，Resume 後沒有 log → 輪替。
6. 低：`can_resume` 沒檢查 Claude transcript → 補上。
7. 低：Codex 離線的重連事件會重置 idle 計時 → 錯誤事件不算活動。
8. 低：Retry from scratch 不沿用授權 → 保留行為，加註解說明。

補的測試見 `room/tests.rs` 從 `resume_continues_the_saved_session_in_the_same_worktree` 到 `claude_arguments_for_fresh_resumed_and_repair_runs`，以及 `runner.rs` 底部的單元測試。

#### 5.1.4 未驗證

- 真實 provider 上的 resume、repair，以及真實模型在 schema 下的行為。
- 新按鈕在 App 裡的畫面與點擊。
- 15 分鐘 idle 與各角色上限的完整時長（測試用約 1 秒的覆寫值）。
- 真實 tmux chat 檢查與真實 transcript 查詢（測試用 stub）。

#### 5.1.5 已接受的殘留風險

- Idle 只看 stdout 行：單一指令靜默超過 15 分鐘會被砍。
- 會 `setsid` 或忽略 SIGTERM 的殘留行程仍可能讓 job 停在 running。
- process group 清理會殺掉 worker 故意留著的行程（例如 dev server）。
- Folder 模式下，舊 mission 的 chat 開著時仍可 Retry from scratch。
- runner 在設定 parent-death signal 之前的瞬間被殺，會留下沒有 pid 檔的孤兒。
- 太舊的 CLI 不認得 schema flag 會直接失敗（第 6 階段處理）。
- Claude 自己的結構化輸出重試耗盡時回報 `is_error`，不會進我們的修復流程（仍可 Resume / Retry）。

#### 5.1.6 複審重點（若需要重做）

- 8 項發現是否真的關閉；可用的話重跑重現腳本。
- `unsafe`：`pre_exec` 閉包是否 async-signal-safe（只有 syscall，沒有配置或鎖）；`prctl` 的 variadic 宣告在 x86-64 Linux 是否正確；PDEATHSIG 綁的是「spawn 的執行緒」，確認在 worker、repair、resume、Main review 每條路徑上該執行緒都活得比子行程久。
- 修正帶來的新問題：process group kill 打錯對象（pid 重用）；group kill 與輸出讀取競爭而截斷最後結果；panic 或提前 return 留下 pid 檔；`.log.prev` 與 `chat_id` 的 log 退路、`recorded_model`、`tail` 的互動；沒有 tmux server 時 Resume 仍應可用；`#[cfg(test)]` 的測試 hook 不外洩到 release。
- 新測試在對應修正被移除時是否會失敗。

#### 5.1.7 複審結果（2026-12-31）

Opus 複審結論：可以出貨。它重建 binary 重跑了重現腳本，確認第 1、4 項已修好；其餘各項逐一移除修正後都有測試會失敗。`pre_exec` 的安全性、spawn 執行緒的存活、process group、log 輪替、沒有 tmux server 的情況、測試 hook 不外洩，都查過沒有問題。

剩下兩個不擋出貨的小項，Sonnet 已補上並逐一確認（移除保護後測試會失敗）：

1. 三個保護被移除時測試仍然全過，需要補測試：
   - `cli()` 裡對 `die_with_parent` 的呼叫（目前只測了 helper 本身）。
   - 寫入 `{id}.pid`（目前的測試是自己建立這個檔）。
   - Folder 模式 Retry from scratch 的「舊行程還在」檢查。
2. Resume 被拒絕時的訊息「Close this mission's chat first」會誤導：分頁的 × 只是隱藏，tmux session 還在。已改成「End this mission's chat session first. Hiding its tab keeps it running.」

複審未涵蓋：真實 CLI 啟動、會自己開新 session（`setsid`）的指令；runner 在 fork 與 `prctl` 之間死掉的極短時間窗；真實 provider 與桌面 UI。

---

### 5.2 第 2 階段：成果可用

目標：worktree 模式的 mission 做完後，成果能進到專案；不再無限累積磁碟；派工前就知道 worktree 會缺什麼。

#### 5.2.1 套用成果到專案（使用者決定：套成未提交變更）

**問題**：worktree 模式的成果「需自行合併」。`src/Mission.tsx` 的 `MissionFiles` 已能列出 worktree 變更並顯示 diff，但沒有套用動作。

**設計（建議）**

- 新增 `ui()` 動作 `apply` `{id}`，只適用 Git 模式（`base` 不是 `folder`）且不在執行中的 mission。
- 取得變更的方式重用 `runner.rs` 的 `source_changes(src, dest, base)`：它已經做「`git diff --binary <base>` ＋ 複製未追蹤的一般檔案」，目前用來把 coding 成果帶進 QA 的 worktree。把 `dest` 換成專案的 repo 目錄（`git_base_dir()`）即可，但要先抽成可預檢的兩步。
- **先檢查再套用**：`git apply --check --binary`，通過才 `git apply --binary`。`git apply` 預設是全有或全無。未追蹤檔案若目標已存在則拒絕。失敗時回傳哪些檔案衝突，什麼都不改。
- **注意**：先前跟使用者描述選項時寫的是 `git apply --3way` 且「不動 index」，這兩者矛盾（`--3way` 隱含 `--index`，會動 index）。建議用上面的「check 後一般 apply」達成「只改工作區」；若要 3-way 合併能力，需另外處理 index，並先跟使用者確認。
- 專案的 HEAD 可能已超過 mission 的 `base`，工作區也可能是髒的（`excludes_changes=1`）。這些情況交給 `git apply --check` 判斷，不要自己猜。
- 記錄事件 `applied`；UI 顯示「已套用」。重複套用會因為變更已存在而被 `--check` 擋下。
- `failed` / `interrupted` 的 mission 也可套用（就是現在的 Recovered files），但 UI 要標示內容未經驗證。
- UI：`MissionFiles` 區塊加「Apply to project」按鈕，按下先顯示將改動的檔案清單與確認對話框。

**測試**：乾淨套用；專案同檔已改且衝突時拒絕且不留半套；未追蹤檔衝突；Folder 模式拒絕；執行中拒絕。

#### 5.2.2 Worktree 與 job 檔案清理

**問題**：沒有任何清理。每個 mission 留下 `rooms/<project>/worktrees/<id>/` 以及 `<id>.log`、`.log.prev`、`.session`、`.activity.json`、`.lock`、`.pid`、`.invalid-response`、response 與 schema 檔。

**設計（建議）**

- 新增 `ui()` 動作刪除工作區（例如 `discard_workspace` `{id}`）：在 `worktrees.lock` 下執行 `git worktree remove --force <dir>`，再 `git worktree prune`。
- 拒絕條件：mission 在執行或排隊中；有 chat tmux session；是某個進行中 review / qa 的 `source`；有未套用的變更且使用者沒有明確確認。
- 封存時詢問是否一併刪除工作區，並顯示大小。不做自動過期刪除（保留證據優先），除非使用者要求。
- 刪除後，Resume、Chat in terminal、Apply 都必須變成不可用（`resumable`、`chat()` 已檢查目錄存在，確認訊息合理）。
- `management.rs` 的 `forget`（移除專案）目前保留 `rooms/<id>` 給 memory 匯入用；移除專案時應清掉該 room 的 worktrees，但保留 `project.sqlite3`。
- room 檢視顯示工作區佔用的磁碟空間。
- log 與 session 檔保留（很小，而且是證據）；只在刪除工作區時一併處理或維持不動，擇一並寫清楚。

#### 5.2.3 派工前檢查

**問題**：worktree 從 `base` commit 建立，不包含未提交變更、未追蹤檔、gitignore 的檔、以及巢狀 repo。真實案例是 worker 進去後發現沒有 `AITeam/` 而 blocked。

**設計（建議）**

- 在 `prepare_workspace`（Git 模式）收集「專案裡有、但 worktree 不會有」的清單：頂層未追蹤與被忽略的項目（`git status --porcelain --ignored`，只取頂層，設上限）、含有自己 `.git` 的子目錄。
- 把清單放進 `delegate` 的回傳（例如 `workspace_warnings`），讓 Main 在派工當下就知道；也放進 worker 的 prompt（現在只有一句「原專案可能有未提交的工作被排除」）。
- 對 task 文字裡像路徑的字串做檢查：專案裡存在但 `base` commit 裡沒有（`git cat-file -e <base>:<path>`）就加警告。這是啟發式，只警告、不阻擋。
- `rpc.rs` 的 `MAIN_GUIDE` 加一句：收到 workspace 警告且任務需要那些路徑時，改請使用者切到 Folder 模式或先 commit。
- UI：待核准的 mission 顯示這些警告。
- **待確認（§3.3 第 2 題）**：每個專案的 setup 指令。只能由使用者在 UI 設定，存在 `room_workspace`，建立 worktree 後在其中執行，有 timeout，輸出寫進 mission log。

#### 5.2.4 選做：Folder 模式的事前快照

Folder 模式直接改專案檔案且「不建立備份」。可在寫入型 mission 開始前記錄 `git stash create` 的 hash（不會改動工作區）與未追蹤檔清單，提供還原。優先度低；若做，要先確認使用者想要。

---

### 5.3 第 3 階段：狀態偵測、通知、用語

#### 5.3.1 以 hook 取代畫面比對（核心）

**問題**（已驗證）

- `src/main.tsx` 的 `Pane`（`term.onWriteParsed`，約 228 到 262 行）每 350 ms 取終端最後 9 行，用 regex 判斷 Permission / Failed / Waiting / Working / Idle。CLI 的 TUI 文字一改就失效。
- `src/Metrics.tsx` 的 `readStatus`（約 4 到 20 行）解析 `◆ model ████░ 42%` 這種格式，那是使用者自訂的 statusline。其他人看不到 context 與費用。

**設計（建議）**

- Dashboard 已經在啟動互動分頁時用 `--settings` 注入 hook（`notes.rs` 的 `arguments`）。第 4 階段會拿掉筆記用的 Stop hook，所以建議做一個通用的 hook 入口（例如執行檔的 `--session-hook` 模式），第 3、4、5 階段共用。**第 3 階段先建這個入口**，第 4 階段再把筆記邏輯移除。
- 事件對應（需先對照 Claude Code 2.1.358 的 hooks 文件確認事件名稱與 payload，未驗證）：`UserPromptSubmit` 與 `PreToolUse` → Working；`Notification`（權限提示、等待輸入）→ Permission / Waiting；`Stop` → Idle；`SessionEnd` → Ended。
- hook 把狀態以原子寫入存到 `<storage>/sessions/<session_id>.json`（`state`、`event`、時間戳）。分頁是用 `--session-id <key>` 啟動的，所以 hook 的 `session_id` 就是分頁的 key（`notes.rs` 的 `respond` 已這樣用）。
- 套用到一般分頁、Main（`room::main_arguments`）和 worker chat（`room/chat.rs`）。
- 前端：hook 狀態夠新時優先採用，否則退回現有 regex。**regex 不要刪**：Codex 的 hook 需要使用者信任（`docs/DEVELOPMENT.md` 記載 Codex hook 執行尚未驗證），hook 失敗時也要有退路。
- Context 用量：`history.rs` 的 `latest_request` 已從 transcript 讀出 `usage`。用最後一次請求的 input ＋ cache read ＋ cache creation 當作目前 context token 數。視窗大小若無法可靠得知就只顯示 token 數，不要猜百分比。statusline regex 保留為額外來源。
- hook 失敗絕不能中斷使用者的 session（`notes.rs` 的 `hook()` 已是這個原則）。

**測試**：hook 入口對各事件的輸出（仿 `notes.rs` 的測試）；前端的狀態合併邏輯抽成純函式以便測試。

#### 5.3.2 桌面通知（核心）

**問題**（已驗證）：程式裡沒有任何通知。App 不在前景時，使用者不知道有 agent 在等。

**設計（建議）**

- 觸發：分頁進入 Permission 或 Waiting 且視窗不在前景；mission 完成、失敗、需要核准或決策；排程檢查需要決策。
- 不加依賴的做法：`main.rs` 已註冊一個 `gio::Application`（`launcher`），可用 `gio::Notification` 搭配 `send_notification`；需要對應的 `.desktop` 檔（`scripts/local.michael.dashboard.desktop` 已存在）。退路是呼叫 `notify-send`。兩者都未驗證，先做最小實驗。
- 若要用 `tauri-plugin-notification`，是新依賴，先問使用者（§3.3 第 5 題）。
- 另外對視窗設 urgency hint。
- 設定裡可關閉；同一事件不重複通知；點通知聚焦視窗並切到該分頁或 mission。

#### 5.3.3 英文用語統一（核心；使用者決定只做這個、不做 i18n）

**問題**：UI、文件、程式混用 Main / Mission / Mission agent / Handoff / Work / Worker / Job / Project room / Session / Tab / Check。

**建議的標準用語**

| 標準用語 | 取代 | 說明 |
| --- | --- | --- |
| Project | Project room、room | 一個受管理的資料夾 |
| Main | Project Main、coordinator | 專案的主對話 |
| Mission | handoff、work、job、worker（指任務時）、mission agent | 一筆被派出去的工作 |
| Decision | decision request | 需要人回答的問題 |
| Session | tab（指 CLI 對話時） | 一個互動式 CLI 對話 |
| Memory | notes、shared progress | 專案記憶 |

**範圍**

- 只改使用者看得到的字串：`src/*.tsx`、後端回傳給 UI 的錯誤訊息、`docs/USER_GUIDE.md`、`README.md`。
- **不改**：MCP 工具名稱（`delegate`、`handoff_get` 等）、資料庫表與欄位、Rust 識別字、`MAIN_GUIDE` 裡給模型看的用語。改這些會動到 prompt 行為和大量測試，不在這次範圍。
- `tests/desktop_smoke.js` 會比對 UI 文字，要同步更新。這個檔案有使用者未提交的改動，小心只改必要的字串。
- `docs/USER_GUIDE.md` 目前有一段在解釋新舊版名稱差異，統一後可簡化。這個檔案也有使用者未提交的改動。

#### 5.3.4 次要項目（範圍待確認，見 §3.3 第 4 題）

- **輪詢改事件**：前端約 12 個計時器（`main.tsx` 的 workers 1 秒、activity 2 秒、titles 3 秒、tmux 5 秒；`Metrics.tsx` 3.5 秒；`Management.tsx` 1.5 與 4 秒；`Mission.tsx` 0.9 到 5 秒；`Overview.tsx`、`ProjectRoom.tsx` 5 秒；`GitPanel.tsx` 10 到 30 秒）。`room::project_workers` 每秒開啟每個 room 的資料庫。建議後端在狀態轉換時發 Tauri 事件，前端只在收到事件或視窗重新可見時重抓；最少也要在視窗隱藏時暫停輪詢。
- **首次使用檢查清單**：自動檢查 CLI 是否在 PATH、是否登入、是否選了模型、是否加了專案。可重用第 6 階段的相容性檢查結果，建議排在第 6 階段之後或一起做。
- **拆分 `main.tsx`**（2,351 行，`App` 約 40 個 `useState`、18 個 `localStorage` key）：風險高、沒有前端測試、驗證只能靠桌面 smoke。建議只在其他項目需要時順手抽出元件，不做一次性大重構。UI 狀態從 `localStorage` 搬到後端檔案是獨立的一步。

---

### 5.4 第 4 階段：Memory（使用者決定：SQLite 為唯一來源）

#### 5.4.1 現況（已驗證）

兩套並行：

- **Markdown 筆記**：`.agent-dashboard/{MEMORY,STATUS,DECISIONS}.md`。`notes.rs` 注入三個 hook：`SessionStart` 注入每個檔案最後 4 KB；`PostToolUse`（matcher `Edit|Write|NotebookEdit|Bash`）建立標記檔；`Stop` 在有標記而 `STATUS.md` 沒更新時 block 一次，要求模型更新筆記。
- **SQLite memory**：`room/schema.sql` 的 `memory` 表（`kind`：finding / progress / decision / verification；`status`：proposed / verified / rejected）。MCP 工具 `memory_query`、`memory_write`、`project_progress`（`rpc.rs`）。互動分頁以 peer token 取得 memory 工具（`progress.rs` 的 `tab_arguments`）。連線時的 startup 快照上限 1800 bytes（`progress.rs` 的 `startup`）。

#### 5.4.2 問題

- 驗證流程沒人走：真實資料 0 筆 verified。
- `runner.rs` 的 `finish_worker` 每次都自動寫一筆 `progress`（blocked 也寫），與 `work.summary` 重複，並佔用 startup 快照的名額。
- 只能新增：沒有 supersede、沒有更新時間。`verify` / `reject_memory` 只對 `proposed` 有效，verified 的記憶錯了無法撤銷。
- 搜尋是把整個查詢字串當子字串（`memory_query` 用 `instr(lower(...))`），多個關鍵字就找不到；`evidence` 不在搜尋範圍。
- Stop hook 的成本與 bug：任何 Bash 都會觸發，每輪多一次模型呼叫；只看 `STATUS.md` 的修改時間，只寫另外兩個檔仍被擋。
- `memory_write` 沒有擋金鑰，只在 prompt 裡要求「不要存 secrets」。
- UI 只有摺疊的最近 12 筆（`ProjectRoom.tsx` 的 Memory 頁），沒有搜尋、篩選、批次操作。

#### 5.4.3 設計（建議）

**A. 移除 Markdown 筆記這條寫入路徑**

要處理的使用點（都要查過再動）：

- `notes.rs`：`arguments`（注入 hook）、`respond`、`hook`、`record`、`tail`、`status_time`；以及 `<storage>/turns/` 標記目錄。
- `agents.rs`：`MEMORY` 常數（叫模型讀寫 md 檔的指示）、`prepare_memory`、`Agent.memory` 旗標、`Agent::arguments`。
- `main.rs` 的 `start`：`management::notes_root` ＋ `notes::arguments`；`--notes-hook` 模式。
- `management.rs`：`notes_root`、`report`（`legacy_notes` 參數）、專案的 `memory` 旗標。
- `overview.rs`：`last_note` 讀 `STATUS.md`。
- `room/progress.rs`：`unverified_status_note` 橋接。
- `management/schedule.rs` 的 `tick`：非 room 模式會把筆記內容放進排程 prompt。
- 測試：`notes::hooks_load_notes_and_request_one_update`、`room::tests::review_depth_survives_restart_and_room_schedule_excludes_markdown`、`management::tests::scheduled_reports_respect_memory_and_scope`、`room::tests::shared_progress_is_bounded_and_scoped_to_one_project`。

**B. 最棘手的點：沒有設定 Main 的專案也要有 memory**

- 現在 `tab_arguments` 在 room 資料庫不存在時回傳空，也就是沒設定 Main 的專案只有 Markdown 筆記可用。拿掉 Markdown 後這些專案會沒有 memory。
- `Room::open` 只有在提供 Main profile 時才建立資料庫，而且 `room::exists()`（檔案存在與否）在多處被當成「這個專案是 room 模式」：`schedule.rs` 的 `room_mode`、`management.rs` 的 `report`、`workspace.rs` 的 `report_dir`、`progress.rs` 的 `tab_arguments`。
- 建議：允許只建立 memory 用的資料庫（有 schema、沒有 `room` 那一列），並把 `exists()` 的語意改成「有 Main 設定」（檢查 `room` 列）。每個 `exists()` 呼叫點都要逐一確認。
- 這會改變「啟用 memory 但沒設 Main」的專案行為，若實作時發現使用者可見的差異，先問使用者。

**C. Markdown 改為唯讀匯出**

- 專案開啟 memory 時，由 SQLite 產生 `.agent-dashboard/MEMORY.md`、`DECISIONS.md`、`STATUS.md`，檔頭註明是產生的、不要手改。memory 變動（寫入、驗證、拒絕、取代）後重新產生。
- 舊筆記匯入一次：以日期條目為單位寫成 `proposed`，`author` 標 `legacy-notes`，`kind` 依檔案對應（MEMORY → finding、DECISIONS → decision、STATUS → progress）。原檔改名保留（例如 `*.md.legacy`），不刪除。
- `SessionStart` 改成注入 SQLite 的快照，或直接依賴 MCP `initialize` 的 `instructions`（已有）。若保留 `SessionStart` hook，它只讀不寫。

**D. `progress` 不再自動寫入**

- 移除 `finish_worker` 裡的自動 INSERT。`project_progress` 的 `tasks` 已來自 `work` 表，足以呈現進度。
- startup 快照的配額改成：verified 的 decision 優先，其次 finding、verification。
- 既有的自動 progress 列保留不動，或標成 superseded，擇一並寫進遷移。

**E. 取代與撤銷**

- `memory` 表加 `supersedes`（指向被取代的 id）、`updated`、`verified_by`；`status` 增加 `superseded`。遷移 `user_version` 4 → 5（第 1 階段用掉了 4）。`schema.sql` 是 `CREATE TABLE IF NOT EXISTS`，新增欄位要用 `ALTER TABLE` 並容許欄位已存在，照第 1 階段 3 → 4 的寫法。
- `memory_write` 接受選填的 `supersedes`。規則建議：新的一筆被 verified 時，舊的才變 `superseded`；模型不能單方面讓 verified 的記憶失效。
- UI 可由人直接「Retire」任何記憶（包括 verified）。

**F. 驗證流程**

- UI 批次 verify / reject；待驗證數量進 Needs attention（`room::inbox`）。
- **待確認（§3.3 第 3 題）**：Main review 以 `close` 結案且 worker `outcome` 為 completed 時，自動把該 mission（`run` 等於 work id）寫的 memory 標成 verified，`verified_by` 記為 `main-review`，與 `human` 區分。UI 要能看出差別。

**G. 搜尋**

- 第一步（零風險）：把查詢拆成詞，每個詞對 title ＋ body ＋ evidence 做 `instr`，以 AND 組合；資料量小，足夠。
- FTS5 的 trigram tokenizer 需要每個詞至少 3 個字元，而中文常見的是 2 個字的詞，所以**不能只靠 trigram**。若之後資料量大到需要 FTS5，長詞走 FTS、短詞退回 `instr`；並先用 `PRAGMA compile_options` 確認系統 SQLite 有編 FTS5（未驗證）。

**H. 其他**

- `memory_write` 加金鑰樣式檢查，命中就拒絕（常見 API key 前綴、私鑰標頭、`token=` / `password=` 後接長字串等）。
- 選做：verified 的 finding 可由使用者點擊「升級」寫入專案的 `AGENTS.md` / `CLAUDE.md` 的標記區段，讓 Dashboard 外的 CLI 也受益。
- Memory 頁面：搜尋、依 kind / status 篩選、批次 verify / reject、Retire、顯示來源 mission 並可點過去。後端 `ui()` 已有 `memory` 查詢動作。

---

### 5.5 第 5 階段：權限與安全

#### 5.5.1 Main 的工具限制改成白名單

**問題**（已驗證）：`room/authorization.rs` 的 `main_restrictions` 對 Claude 用 `--disallowedTools Bash,Edit,Write,MultiEdit,NotebookEdit,Agent,Task`。

- 這是黑名單，擋不住使用者安裝的 plugin 或其他 MCP server 的工具，所以「Main 不動手」沒有真正被強制。
- `MultiEdit` 已不存在，會造成啟動警告「Deny rule MultiEdit matches no tool」。使用者在 2026-12-29 的 session 就遇到過。

**設計（建議）**

- Claude：改用 `--tools "Read,Grep,Glob"`（`--tools` 存在於 2.1.358，runner 的規劃呼叫已用 `--tools ""`）加上 `--strict-mcp-config`，只載入 Dashboard 的 MCP server。
- 需要先驗證：`--tools` 限制內建工具時，`mcp__dashboard__*` 是否仍可呼叫；`--strict-mcp-config` 與 `--resume` 併用是否正常。用假 endpoint 探測或一次便宜的真實呼叫。
- Codex 的 Main 已是 `--sandbox read-only`，但仍會載入使用者設定裡的其他 MCP server，評估是否也要限制。
- `chat.rs` 與 runner 裡 worker 的 `--disallowedTools Agent,Task` 可維持。

#### 5.5.2 可驗證的使用者授權

**問題**（已驗證）：`delegate` 的 `user_authorization`（`quote`、`scope`、`turn`）全部由 Main 模型自己填（`authorization.rs` 的 `authorization()`，`mod.rs` 的註解寫明是「Native Main attests」）。被 prompt injection 影響的 Main 可以捏造使用者同意。

**設計（建議）**

- Main session 注入 `UserPromptSubmit` hook（用 §5.3.1 的通用 hook 入口），把使用者實際輸入的文字（設上限）寫進 room 資料庫的新表，並由 hook 產生 turn ID，透過 hook 的 additional context 告知模型。
- `delegate` 驗證：`turn` 必須是 hook 發出的 ID，且 `quote`（正規化後）是該筆使用者輸入的子字串。
- hook 不可用時（例如 Codex 尚未信任 hook）：退回現行的自我聲稱，但把授權標成未驗證，並建議讓未驗證的授權一律進 `approval`（需 Dashboard 核准）。這個退路的嚴格程度是安全姿態，實作前跟使用者確認。
- 使用者輸入只存在本機 room 資料庫（目錄權限 0700），保留最近若干筆即可。
- 需要驗證 `UserPromptSubmit` 的 payload 欄位與 additional context 的行為（未驗證）。
- 受影響的測試：`room::tests::mcp_scope_memory_and_handoffs`、`chat_chain_blocks_replay_but_accepts_a_fresh_go_ahead_after_completion` 等。

#### 5.5.3 Claude worker 的權限模式（**待使用者決定，開始前必問**）

**問題**（已驗證程式碼，未驗證實際行為）：runner 對 Claude worker 只在唯讀角色加 `--permission-mode plan`；coding / qa / report 沒有指定權限模式。`-p` 模式下不能互動核准，所以能否 Edit 和 Bash 取決於每位使用者的全域設定。而且不像 Codex 有 `workspace-write` sandbox。`docs/DEVELOPMENT.md` 記載 live-provider 的派工尚未驗證。

**要問的選項**

- A：`--permission-mode acceptEdits` 加上 Bash 白名單（常見的 build / test 指令）。最保守，可能擋到正常指令。
- B：使用 CLI 的自動核准模式（若該帳號可用）。
- C：只在 worktree 模式放寬到不詢問，Folder 模式維持保守。
- D：維持現狀，沿用使用者的全域設定，但在文件與相容性檢查中說明。

問之前先做一次實測，確認現狀下 worker 在使用者環境裡實際會發生什麼，把結果一起給使用者。

---

### 5.6 第 6 階段：工程面

#### 5.6.1 CI

- 現況（已驗證）：`.github/` 只有 issue 範本。
- 建議新增 `.github/workflows/ci.yml`（Ubuntu 24.04）：安裝 Tauri 的 Linux 依賴與 `libsqlite3-dev`、`tmux`；`npm ci`；`npx tsc --noEmit`；`cargo test`；`cargo build`；`python3 tests/project_room_smoke.py`。CI 不用 `--offline`。
- 不要放 `tests/pty_smoke.py`（會啟動真實 CLI）和桌面 smoke。
- 只建立檔案；是否 push、是否啟用由使用者決定。遠端是 `github.com/chianshih/agent-dashboard`。

#### 5.6.2 CLI 相容性檢查

- 問題：harness 依賴 CLI 的 flag 名稱、stream-json 事件形狀、transcript 格式、TUI 字串，而 CLI 更新頻繁。
- 建議：App 啟動時與 Agents 設定頁執行 `claude --version`、`codex --version`，並從 `--help` 檢查必要 flag 是否存在。依版本快取結果。
- 要檢查的 flag（從程式碼整理，實作時重新 grep 確認）：
  - Claude：`--json-schema`、`--tools`、`--disallowedTools`、`--permission-mode`、`--session-id`、`--resume`、`--settings`、`--mcp-config`、`--strict-mcp-config`、`--append-system-prompt`、`--output-format`、`--system-prompt-snapshot`、`--effort`、`--model`。
  - Codex：`exec` 的 `--output-schema`、`--output-last-message`、`--json`、`--sandbox`、`--no-subagents`、`--skip-git-repo-check`、`--ignore-user-config`；`exec resume`；`resume --include-non-interactive`；`-c`。
- 顯示：CLI 不存在、缺少 flag、版本不在已驗證清單（目前是 Claude Code 2.1.357 / 2.1.358、Codex 0.180.0）時給提示。
- 同時解決第 1 階段的風險：CLI 不支援 schema flag 時 runner 省略該 flag，退回 prompt 加容錯解析。
- 結果可供 §5.3.4 的首次使用檢查清單使用。

#### 5.6.3 成功率指標與小型 eval

- 問題：沒有任何量測。3 個 mission 全失敗這件事是手動查資料庫才發現的；`MAIN_GUIDE` 和 worker prompt 的改動無法衡量。
- 建議：
  - 從 `work` 與 `events` 統計每個角色、provider、model 的數量、完成 / blocked / failed / interrupted 比例、耗時、repair / resume / retry 次數。
  - 失敗原因分類（輸出不合法、超時、idle、CLI 非零結束、review 失敗），存成欄位或事件種類，不要事後解析 summary 文字。
  - 每個 mission 的費用：Claude 的 `result` 事件有 `total_cost_usd`，在執行當下存進 `work` 的新欄位（log 有大小上限，事後不一定讀得到）。Codex 沒有對應欄位，維持「未計價」。
  - UI：專案頁或 Overview 加一個小的可靠度面板。
  - 小型 eval：一個 fixture repo 加 5 到 10 個固定 mission。mock 版進 CI；真實版放在 `--ignored`，由人手動跑，用來回歸 prompt 與模型路由的改動。

#### 5.6.4 價格表

- 問題（已驗證）：`cost.rs` 的 `estimate`（約 44 到 84 行）把價格寫死在程式裡，新模型會變成未計價（例如 `claude-fable-5-2` 不在表裡）；函式一開始就 `strip_prefix("claude-")`，所以 Codex 對話不計價（只有 commit message 草稿透過 `cost/drafts.rs` 計價）。
- 建議：搬到附 `updated` 日期的 JSON 資料檔（仿 `mission_models.json`），未計價的項目在 UI 明確顯示，允許使用者在資料目錄放覆寫檔。不要填不確定的價格。
- 注意 `cost.rs` 和 `cost/drafts.rs` 有使用者未提交的改動，動之前先看清楚。

#### 5.6.5 重寫 AGENTS.md

- 現況：內容描述的是研究文件 repo，並寫著沒有原始碼和測試。它被 `.git/info/exclude` 排除，不在版本控制裡。
- 建議：改寫成真實的專案結構、建置與測試指令（§4）、程式風格（精簡、少抽象、不加依賴）、不可跑的測試、Git 約定。是否納入版本控制由使用者決定。

#### 5.6.6 選做：前端純函式測試

- `Metrics.tsx` 的 `readStatus` 與 `main.tsx` 的狀態 regex 是純函式，適合用各 CLI 版本的畫面片段當 fixture 測試。
- 測試框架是新的 dev 依賴（§3.3 第 5 題）；不加依賴的話可評估 Node 內建的 test runner。

---

## 6. 風險與未驗證事項總表

| 項目 | 狀態 |
| --- | --- |
| 真實 provider 上的 mission 派工、review、resume、repair | 未驗證（只有 mock 與假 endpoint） |
| 所有 UI 改動的實際畫面 | 未驗證（沒有啟動過 App） |
| `tests/desktop_smoke.sh` | 整個計畫期間未跑 |
| Codex hook 的執行與信任持久性 | 未驗證（`docs/DEVELOPMENT.md` 原本就記載） |
| Claude hook 事件名稱與 payload（第 3、5 階段依賴） | 未驗證，實作前查文件 |
| `--tools` 與 MCP 工具、`--strict-mcp-config` 與 `--resume` 的互動 | 未驗證 |
| `gio::Notification` 或 `notify-send` 在目標桌面的行為 | 未驗證 |
| 系統 SQLite 是否編入 FTS5 | 未驗證 |
| 第 1 階段的殘留風險 | 見 §5.1.5 |

---

## 附錄 A：架構速覽

**資料位置**：`~/.local/share/agent-dashboard/`（或 `$XDG_DATA_HOME/agent-dashboard/`，由 `management::storage()` 決定）

- `board.json`：專案清單、排程、舊式 job（`management.rs` 的 `Store`，以 `board.lock` 保護）。
- `rooms/<project id>/project.sqlite3`：該專案的 room 資料庫（WAL）。
- `rooms/<project id>/worktrees/<work id>/`：Git 模式 mission 的隔離工作區。
- `rooms/<project id>/<work id>.{log,log.prev,session,activity.json,lock,pid}`：每個 mission 的檔案。
- `worker-profile.json`：預設 worker 模型設定。
- `turns/`：筆記 Stop hook 的標記（第 4 階段會移除）。

**執行檔的模式**（`main.rs` 的 `main`）

- 無參數：桌面 App。
- `--dashboard-room-mcp <root> <project> <token>`：給 Main 的 MCP server（完整工具）。
- `--project-memory <root> <project> <token>`：給互動分頁與 worker 的 MCP server（只有 memory 工具）。
- `--room-run <root> <project> <work id>`：runner，執行一個 mission 及其 review。
- `--notes-hook`：筆記 hook。
- `--handoff`：舊式 relay。

**主要模組**（`src-tauri/src/`）

| 檔案 | 職責 |
| --- | --- |
| `main.rs` | PTY 與 tmux session、Tauri 指令註冊、各 CLI 模式入口 |
| `room/mod.rs` | `Room`、資料庫遷移、`insert_work`、`approve`、`ui()` 動作、memory 讀寫 |
| `room/runner.rs` | 啟動 CLI、解析結果、Main review、timeout、復原 |
| `room/rpc.rs` | MCP server、工具定義、`MAIN_GUIDE` 與 `WORKER_GUIDE` |
| `room/authorization.rs` | 聊天授權、額度、worker profile、Main 的工具限制 |
| `room/workspace.rs` | Git / Folder 模式、`prepare_workspace`、單一寫入者 |
| `room/chat.rs` | 以互動方式接續 worker 的原生 session |
| `room/progress.rs` | peer token、`project_progress`、startup 快照 |
| `room/activity.rs` | 工具步驟摘要、`inspect_work`、Recovered files |
| `room/db.rs` | 手寫 SQLite FFI |
| `notes.rs`、`agents.rs` | Markdown 筆記 hook、模型 profile 與 flag |
| `management.rs`、`management/schedule.rs` | 專案清單、排程檢查 |
| `history.rs` | 讀 Claude transcript：搜尋、標題、最後一次請求的 usage |
| `cost.rs`、`cost/drafts.rs` | 每日費用估算 |
| `git.rs`、`git/message.rs` | Git 面板、產生 commit 訊息 |

**Mission 狀態**（`work.state`）

- 等待人：`approval`（待核准）、`decision`（待回答）。
- 進行中：`queued` → `running` → `review_queued` → `reviewing`。
- 結束：`completed`、`blocked`、`failed`、`interrupted`、`review_failed`、`rejected`、`answered`。
- 限制：同時最多 3 個進行中（`MAX_ACTIVE`）、最多 12 個等待人（`MAX_PENDING`）、追加深度最多 2（`MAX_DEPTH`）；有未回答的 decision 時不能開始新工作（`ready()`）。
- runner 以 `<id>.lock` 的檔案鎖確保同一個 mission 只有一個 runner；`recover_jobs` 每 5 秒檢查，把沒人持鎖的 `running` / `reviewing` 標成 `interrupted`，重新喚醒 `queued` / `review_queued`。

**角色**：report、research、simple、coding、review、qa。唯讀角色是 review、research、simple（`workspace::read_only`）。

**前端**（`src/`）：`main.tsx`（App、終端分頁、側欄）、`ProjectRoom.tsx`（專案頁：missions、memory、automation、workspace）、`Mission.tsx`（mission 詳情）、`Management.tsx`、`Agents.tsx`、`Overview.tsx`、`GitPanel.tsx`、`DailyCost.tsx`、`Metrics.tsx`。

## 附錄 B：版本與環境

- Ubuntu 24.04、Linux 7.0.0-44。
- Claude Code 2.1.358、Codex CLI 0.180.0。
- 需要：Node 20+、stable Rust、tmux 3.4、Git、SQLite 3.38+ 開發庫、Tauri 的 Linux 依賴。
- 詳細的開發與打包說明在 `docs/DEVELOPMENT.md`。
