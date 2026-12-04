# Screen Snip

> Lightning-fast Windows screenshot tool built with Tauri 2 + React. WeChat-style snipping with DXGI Desktop Duplication (~60ms hot capture), window snap, annotations, magnifier, pin-to-screen and multi-monitor support.

微信桌面端风格的 Windows 截屏工具。托盘常驻、全局热键唤起，基于 DXGI Desktop Duplication 采集，热态端到端截屏约 60ms，支持多屏同帧、窗口吸附、标注、放大镜与贴图钉图。

## 功能特性

- **极速截屏**：DXGI 桌面复制优先（常驻 duplication + 帧缓存，GDI 自动回退），启动预建覆盖窗，热键按下即出画面；显示器休眠唤醒后主动重建采集链路，避免首次唤起卡顿
- **多屏支持**：各屏并行采集，同一帧画面跨屏框选
- **窗口吸附**：按 Z 序枚举窗口 + DWM 扩展外框，鼠标悬停自动吸附窗口区域
- **六种标注**：矩形、椭圆、箭头、画笔、马赛克、文字，支持撤销（Ctrl+Z）
- **放大镜**：像素级取点辅助，精确框选
- **贴图钉图**：选区一键钉在屏幕上（Snipaste 式置顶悬浮窗），图像仅存内存
- **复制 / 保存**：一键复制到剪贴板或保存为 PNG，保存目录可配置
- **托盘常驻**：全局热键（默认 `Alt+A`，可在设置中修改）、开机自启开关
- **两段式取消**：Esc 先退出标注/框选，再退出截屏

## 环境要求

- Windows 10 / 11（x64）
- [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)（Win11 自带，Win10 一般已随 Edge 安装）

## 安装

从 Releases 下载 NSIS 安装包（支持按用户 / 按机器安装，中英文界面）。

## 使用方法

| 操作 | 说明 |
| --- | --- |
| `Alt+A`（默认） | 唤起截屏，可在设置页修改热键 |
| 拖拽框选 / 单击窗口 | 选定截屏区域 |
| 工具栏 | 矩形 / 椭圆 / 箭头 / 画笔 / 马赛克 / 文字 |
| `Ctrl+Z` | 撤销标注 |
| 贴图按钮 | 将选区钉在屏幕上 |
| `Enter` / 完成按钮 | 确认（复制） |
| 保存按钮 | 保存为 PNG |
| `Esc` | 两段式取消 |

## 从源码构建

依赖：[Node.js](https://nodejs.org/) 18+、[Rust](https://rustup.rs/) stable（MSVC 工具链）、Visual Studio C++ 生成工具。

```bash
npm install

# 开发模式
npm run tauri dev

# 打包（产物为 NSIS 安装包）
npm run tauri build

# 单元测试
npm run test          # 前端 vitest
cargo test --manifest-path src-tauri/Cargo.toml   # Rust
```

## 技术栈

- **前端**：React 19 + TypeScript + zustand + Canvas 2D（Vite 构建）
- **后端**：Rust + Tauri 2，Win32 API（EnumWindows / DWM / WM_DISPLAYCHANGE 监听）
- **采集**：DXGI Desktop Duplication（D3D11 设备按适配器 LUID 缓存），GDI BitBlt 回退
- **供图**：内存 PNG 通过自定义 `snip://` 协议按会话 token 传输，不落盘

## 已知限制

- Windows 原生菜单、网页自绘弹层等无独立 HWND 的区域无法窗口吸附（可手动框选）
- 锁屏状态下无法截屏

## Roadmap

- [ ] OCR 文字识别
- [ ] 滚动长截屏
- [ ] 取色器
- [ ] 标注 redo

## License

待定。
