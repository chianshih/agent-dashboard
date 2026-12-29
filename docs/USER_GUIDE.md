# Agent Dashboard 快速上手

## 安裝

適用於 **Ubuntu 24.04 LTS（x86-64）**。先安裝並登入 Claude Code 或 Codex。

[下載 .deb 安裝包](https://github.com/chianshih/agent-dashboard/releases/tag/v0.1.0-prototype.2)，雙擊安裝後，從應用程式選單開啟 **Agent Dashboard**，或在終端機輸入 `agent-dashboard`。

## 第一次派工

1. **Agents → Defaults**　選擇帳號可用的模型，按 **Save defaults**。
2. **Projects & decisions → Add project**　選擇可信任、至少有一次提交的 Git 專案。
3. **Open project Main**　告訴 Main 你要的成果，例如「幫我整理這週的 Git 提交，寫成一份 Markdown 週報。」
4. **Mission agents**　在左側點選任務，查看進度、產出的檔案和審查結果。

派工可能產生模型費用。想逐次確認，可在 **Project room → Advanced automation** 選擇 **Require Dashboard review**。

## 常用操作

| 我想要… | 怎麼做 |
| --- | --- |
| 只討論，先不派工 | 告訴 Main「先討論，不要派工」。 |
| 查看 Claude 和 Codex 的共享進度 | 開啟 **Project room → Shared progress**。 |
| 追問執行任務的 Agent | 審查結束後，若對話仍可恢復，按 **Chat in terminal**。 |
| 收起任務分頁 | 按分頁的 **×**。任務會繼續執行，可從左側重新開啟。 |
| 任務失敗，想找回檔案 | 先看 **Recovered files**。檔案尚未驗證，請檢查後再使用。 |

任務產生的修改保留在獨立的 Git worktree，需自行合併到原分支。

[回報問題或建議](https://github.com/chianshih/agent-dashboard/issues/new/choose) · 公開貼文前請移除金鑰、私人路徑和對話內容。
