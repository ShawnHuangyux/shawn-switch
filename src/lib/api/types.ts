// 前端统一使用 AppId 作为应用标识（与后端命令参数 `app` 一致）
// "gemini" / "grokbuild" are surface-retired (trim v4 S1): the literals stay only
// because routing helpers and legacy data still name them; no UI lists them.
export type AppId =
  | "claude"
  | "claude-desktop"
  | "codex"
  | "gemini"
  | "grokbuild";
