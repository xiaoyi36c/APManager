# APManager — 蓝色星原：旅谣 Model Importer

本地 mod 管理器，为《蓝色星原：旅谣》（Azur Promilia，官网直装版 / TapTap 渠道版）提供
3DMigoto 加载器的免部署注入方案。

加载器为 [3DMigoto 1.4.9](https://github.com/bo3b/3Dmigoto)（GPL，bo3b/DarkStarSword/Chiri），
由 APManager 后端**内置原生注入器**（Rust，复用 SSMT4 验证过的注入语义）以**进程注入**方式加载，
游戏目录不落任何文件。

> 桌面端使用 **Tauri 2 + React 19 + TypeScript + Tailwind CSS 4**。

## 功能

- 游戏目录多平台识别：上次记录 → 注册表卸载项 → 各盘符常见路径扫描，**同时识别 TapTap 渠道版与官网直装版**并标注归属渠道；「自动检测」优先当前渠道，**切换渠道时自动切换到对应安装目录**；也支持手动浏览
- 一键准备：在 APManager 工作目录创建 `Mods\` / `ShaderFixes\`、刷新加载器文件 → 写入清单；**游戏目录不落任何文件**
- 进程注入：点「启动游戏」时由内置原生注入器把 3DMigoto 注入游戏进程，游戏目录始终保持原版；
  不通过 APManager 启动（双击游戏）不会加载 3DMigoto
- 渠道支持：官网直装版（直启 + 父进程伪装挂起注入，实测全通）/ TapTap 渠道版（自动降级 deep link 由客户端拉起）；启动方式可选：直接启动（默认）/ 平台客户端 / Shell / 手动
- 注入方式：**Direct**（远程线程，等 `UnityPlayer.dll` 就绪后注入）；旧配置里的 Hook 已并入 Direct
- 一键卸载：按清单精确还原或删除，`Mods\` 中的用户文件永久保留
- Mods 管理：按「角色目录 / Mod 文件夹」列出，一个文件夹 = 一个 Mod，整目录启用/停用（`DISABLED_` 前缀）
- 运行状态实时监测（游戏进程 / 已准备 / 已注入）

## 开发

### 环境要求

| 依赖 | 说明 |
| --- | --- |
| Node.js ≥ 20.19 | 前端构建（Vite 6） |
| Rust ≥ 1.77（msvc 工具链） | Tauri 后端，`rustup default stable-msvc` |
| Visual Studio 生成工具 2022 | 需勾选 "使用 C++ 的桌面开发"（MSVC + Windows SDK） |
| WebView2 Runtime | Win11 自带 |
| 管理员权限 | 反作弊要求游戏提权启动（非提权时游戏弹「反作弊初始化失败(5)」），注入也需要同等权限；正式 exe 清单已固定 `requireAdministrator`，开发调试请在**管理员终端**跑 `npm run tauri dev` |

### 常用命令

```powershell
npm install            # 安装前端依赖
npm run tauri dev      # 开发模式（热重载）
npm run tauri build    # 构建安装包（NSIS，输出在 src-tauri\target\release\bundle\）
npm run icons          # 重新生成应用图标（scripts/generate-icons.mjs）
npm run pack:apmi      # 打包 APMI 运行时 → dist-apmi\（zip + apmi.json，上传 GitHub Release）
npm run typecheck      # TypeScript 类型检查
```

## 包结构

```
APManager\
├── src\                      React 前端（UI 与交互）
├── src-tauri\                Tauri 2 后端（Rust：检测/安装/卸载/启动/Mods）
│   ├── src\                  commands / game / install / mods / config / paths
│   ├── tauri.conf.json       窗口与打包配置（安装包不含运行时）
│   └── icons\                应用图标（npm run icons 生成）
├── Resources\
│   └── Loader\               APMI 运行时源文件（npm run pack:apmi 打包上传 Release，不随安装包分发）
└── scripts\                  图标生成、运行时打包等辅助脚本
```

## 使用方法（打包后的 exe）

1. 点击 **[自动检测]** 定位游戏（也支持注册表 / 全盘常见路径扫描 / 手动浏览）
2. 首次使用先点首页 **[下载 APMI 运行时]**（约 3.5 MB，从 GitHub Release 获取）
3. 点击 **[准备运行环境]** —— 在 APMI 目录（默认 `<安装目录>\data\APMI`，设置里可改到任意位置）
   准备 `Mods\` / `ShaderFixes\`、刷新运行时文件、写入清单。游戏目录**不会**出现任何文件
4. 点 **[启动游戏]**：启动游戏 → 把 3DMigoto 注入游戏进程，**游戏目录始终保持原版**；
   双击游戏启动则不会加载 3DMigoto
   —— 默认的「直接启动」直接拉起 `AzurPromilia.exe`（未发现强制启动器参数），
   未成功时自动回退到 TapTap 平台
   —— APManager 需以**管理员身份**运行（反作弊要求游戏提权，注入也需要同等权限）
4. 「设置 → 启动」可选择启动方式并设置超时：

   | 启动方式 | 说明 |
   | --- | --- |
   | 直接启动 | APManager 直接拉起 `AzurPromilia.exe`，无需平台进程（默认） |
   | 启动器 | APManager 拉起 TapTap 平台，由你启动游戏，进程出现后自动注入 |
   | Shell | 通过系统命令拉起平台，原生方式被拦截时改用 |
   | 手动 | 游戏由你启动，APManager 等游戏进程出现后注入 |

   注入方式为内置原生注入器的 **Direct**（远程线程 `LoadLibraryW`，等 `UnityPlayer.dll` 模块就绪再注入）；
   旧配置里的 `hook` 值按 Direct 执行

5. **[卸载]** 清理清单与旧版残留，**Mods 中的用户文件永久保留**
6. **[取消注入]** 清除注入状态并清理旧版残留在游戏目录里的加载器（APManager 启动时也会自动清理）

## Mods 工作流

1. 游戏内猎取：小键盘 1/2 浏览像素着色器（目标模型消失即命中），3 标记导出（hash 自动进剪贴板）
2. 导出的反编译文件在 APMI 目录的 `ShaderFixes\`（默认 `%APPDATA%\APManager\APMI\ShaderFixes`，设置里可换位置）
3. 修改后的 mod 放进同一 APMI 目录的 `Mods\<角色目录>\<Mod 名>\`（一个文件夹 = 一个 Mod，自动递归加载，可在界面中一键启停）
4. **F10** 重载配置生效

## 游戏内按键（可视化键帽）

猎取热键绑定在**小键盘 1/2/3**，没有小键盘的笔记本无法手动按下。主窗口「调试模式」与调试悬浮窗
里的「游戏内按键」面板把这些热键做成可视化键帽，**点击键帽即向游戏发送对应按键**：

| 键帽 | 作用 |
| --- | --- |
| 「狩猎模式」开关 | 写入 `hunting = 1/0`（配合 F10 生效，平时零开销） |
| `F4` | 开关猎取模式（需先用 F10 启用过一次） |
| `F10` | 重载配置（重新加载 Mods 与着色器） |
| `小键盘1` | 上一个像素着色器（目标消失即命中） |
| `小键盘2` | 下一个像素着色器（目标消失即命中） |
| `小键盘3` | 标记导出（hash 自动进剪贴板） |
| `小键盘4/5/6` | 顶点着色器：上一个 / 下一个 / 标记 |
| `小键盘7/8/9` | 索引缓冲：上一个 / 下一个 / 标记 |
| `小键盘÷ × −` | 顶点缓冲：上一个 / 下一个 / 标记 |
| `小键盘0` | 切换标记模式（skip / pink 等） |

发送前会自动把游戏窗口切到前台，游戏未运行时键帽置灰。

## 卸载与回滚

- APManager 只在 APMI 目录（默认 `<安装目录>\data\APMI`，设置 → APMI 运行时 可改到任意位置，
  也可直接指向已安装的 APMI）保存加载器、`Mods\`、`ShaderFixes\`，
  以及配置目录下的 `state.json` 准备记录
- 卸载会删除清单与旧版残留（`d3d11.dll / d3dcompiler_46.dll / d3dcompiler_47.dll / d3dx.ini / _APManager\`），
  **Mods 中的用户文件保留**
- 手动回滚到纯净状态：游戏目录本就不含加载器文件，无需任何操作

## 免责声明

- 本工具与蛮啾网络、TapTap 及《蓝色星原：旅谣》官方无关，仅供本地学习研究
- **游戏含 ACE 反作弊，使用存在账号处罚风险，请自行评估**，仅建议用于合规场景
- 请勿用于破坏游戏公平性的用途
