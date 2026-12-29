# Agent Dashboard

在 Ubuntu 桌面上管理 Claude Code 和 Codex。用 Main 討論需求，把開發、查資料、測試或報告交給 Mission Agent，再從同一個工作區查看進度和程式碼變更。

**公開招募內測 · Ubuntu 24.04 LTS（x86-64）**

[下載 .deb 和校驗檔](https://github.com/chianshih/agent-dashboard/releases/tag/v0.1.0-prototype.2) · [使用手冊](docs/USER_GUIDE.md) · [回報問題或建議](https://github.com/chianshih/agent-dashboard/issues/new/choose)

## 開始試用

1. 安裝並登入 Claude Code 或 Codex，確認終端機能執行 `claude` 或 `codex`。
2. 安裝下載的 `.deb`，從應用程式選單或輸入 `agent-dashboard` 開啟。
3. 在 **Agents → Defaults** 選擇帳號可用的模型。建議先用有初始提交的測試 Git 專案，試試派工、接回對話和跨模型共享進度。

內測版請只開啟可信任的專案。派工可能產生模型費用，Git worktree 只隔離檔案變更。回報問題前請移除帳號、金鑰、私人路徑與對話內容。

[開發與打包](docs/DEVELOPMENT.md) · [Apache-2.0](LICENSE) · [第三方授權](THIRD_PARTY_NOTICES.md)
