APManager Mod 目录说明（APMI 框架）
==========================================

把 mod 文件夹放进本目录（Mods\）即可自动加载，
APMI 的 d3dx.ini 已启用 include_recursive = Mods，
子文件夹中的 mod 也会被自动递归加载，无需手动编辑任何配置。

命名约定（继承 3DMigoto 生态习惯）：
  - 每个 mod 一个子文件夹，例如 Mods\某某角色\
  - mod 内的 [TextureOverride]/[ShaderOverride] 段写在 .ini 中，hash 用猎取模式获取
  - mod 可在 APManager 界面中一键启用/停用（DISABLED_ 前缀，会被 exclude_recursive 忽略）
  - 支持 APMI 框架的 mod.ini（模组注册 API、ShapeKeys、骨骼合并等）

注意：
  - 卸载 APManager 时本目录会被保留，不会误删你的 mod。
  - 猎取操作流程：开启「狩猎模式」（F10 重载生效）→ 游戏内按 小键盘0 开启猎取
    → 小键盘 1/2 浏览像素着色器（模型消失即为目标）→ 3 标记导出到 ShaderFixes\
    → F10 重载生效。
