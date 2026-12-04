# Screen Snip 设计文档 —— Windows 微信风格截屏工具

日期：2026-11-23
状态：已与用户确认方案（标准标注版 / Tauri 2 + React / 打包 exe）
目录：`F:\TraeWork\screen-snip`

## 1. 目标与范围

### 1.1 目标
实现一个 Windows 桌面截屏工具，核心交互对齐微信桌面端截屏：全局热键冻结屏幕 → 框选/窗口识别 → 标注 → 复制/保存。常驻托盘，NSIS 安装包 + 绿色 exe 交付。

### 1.2 范围内（标准标注版）
- 全局热键唤起（默认 Alt+A，可配置）
- 触发瞬间冻结全部显示器画面
- 拖拽框选、窗口智能识别（悬停高亮、单击选中）
- 选区 8 向手柄调整 + 整体移动
- 放大镜（像素级放大 + 十字线 + RGB + 坐标）、选区尺寸标签
- 标注工具栏：矩形、椭圆、箭头、画笔、马赛克、文字、撤销；颜色/线宽可选
- 完成：复制到剪贴板（✓/Enter/双击选区）、保存 PNG（对话框）
- 取消：Esc / 右键
- 托盘常驻：截图、设置、开机自启开关、退出
- 设置窗口：热键录制修改、开机自启、默认保存目录
- 多显示器 + 高 DPI 支持
- 贴图钉图（基础版，见 #24）：工具栏"贴图"把原始选区（不含标注）钉为置顶悬浮窗；拖动、滚轮光标锚定缩放、双击/Esc 关闭、右键复制/保存/关闭、多张共存；仅内存，退出即消失

### 1.3 范围外（明确排除）
- OCR 提取文字、翻译
- 贴图进阶：缩略图导航、透明度调节、贴图标注、跨重启保留
- 滚动长截图、录屏/GIF
- 标注重做（redo）、标注二次编辑（移动/删除已提交标注，微信同样不支持）
- 跨显示器选区（微信选区不跨屏，本工具一致）
- macOS / Linux 适配（依赖库跨平台，但只验收 Windows）

## 2. 技术选型（已核实）

| 依赖 | 用途 | 说明 |
|---|---|---|
| Tauri 2 | 应用框架 | 沿用 git-desktop 约定：React 19 + zustand 5 + Vite + TS |
| xcap（0.6.x） | 截屏 + 窗口枚举 | `Monitor::all()` / `capture_image()` / `Window::all()`，Windows 支持已确认 |
| tauri-plugin-global-shortcut（v2） | 全局热键 | Rust 侧 `Builder::with_handler` 注册；**被其他进程占用时注册静默失败**，需 `is_registered` 检测并提示 |
| arboard（3.x） | 剪贴板写图 | Windows CF_DIB 图像写入 |
| tauri-plugin-dialog（v2） | 保存文件对话框 | |
| tauri-plugin-autostart（v2） | 开机自启 | 设置项开关 |
| tauri-plugin-single-instance（v2） | 单实例 | 二次启动时唤起已有实例截图 |
| image（xcap 传递依赖） | PNG 编码/裁剪 | |

版本号在实现时以 crates.io / npm 当前稳定版锁定。

## 3. 架构

### 3.1 分层原则
- **Rust = 能力层**：截屏、窗口矩形枚举、热键、剪贴板、文件保存、托盘、覆盖窗口生命周期、配置读写。不含任何 UI/交互逻辑。
- **React = 交互层**：每个显示器一个覆盖窗口页面；Canvas 2D 绘制冻结图、遮罩、选区、标注；React DOM 渲染工具栏、放大镜信息、文字输入框、设置窗口。
- 通信仅通过 Tauri command（前端→Rust）与 event（Rust→前端）。

### 3.2 覆盖窗口策略（方案 A：冻结画面，无透明窗口）
热键触发时 Rust **先截屏后开窗**：每个显示器创建一个无边框、置顶、跳过任务栏、全屏尺寸的窗口，窗口内容即该显示器的冻结截图。暗色遮罩是画在截图上的半透明层，而非窗口透明。由此绕开 WebView2 透明合成问题，且保证所见即所得。

### 3.3 Rust command / event 清单

| 名称 | 方向 | 签名要点 |
|---|---|---|
| `get_capture(monitor_id)` | cmd | 返回 `{ image_path, x, y, width, height, scale_factor }`（物理像素）；image_path 为临时 PNG，前端经 asset 协议加载 |
| `get_window_rects()` | cmd | 返回截屏时刻枚举的窗口矩形列表 `[{ x, y, w, h }]`（物理像素，已过滤不可见/最小化窗口与本程序窗口） |
| `copy_image(png_base64)` | cmd | arboard 写剪贴板，成功/失败返回 Result |
| `save_image(png_base64, path)` | cmd | 写 PNG 文件 |
| `close_overlays()` | cmd | 关闭全部覆盖窗口并清理临时 PNG |
| `get_config()` / `set_config(config)` | cmd | 配置读写；set_config 触发热键重新注册 |
| `pick_save_dir()` | cmd | 目录选择对话框（设置窗口用） |
| `overlay-ready(monitor_id)` | cmd | 前端画布首帧就绪上报，Rust 据此确保窗口前置焦点 |
| `overlay-mounted(monitor_id)` | cmd | 前端事件监听注册完成后上报；冷启动派发前据此等待全部屏挂载 |
| `hotkey-failed` | event | 热键注册失败通知（设置窗口提示） |
| `pin_selection(monitor_id, x, y, w, h)` | cmd | 裁剪当前会话选区（物理像素）为置顶贴图窗，返回贴图 id；**必须 `#[tauri::command(async)]`**（见 #24） |
| `pin_info(id)` | cmd | 贴图图像物理尺寸与来源屏缩放（缩放/复制用） |

截屏数据传递（实现偏差见 #15、#18~#20）：Rust 将每屏 **PNG 编码后的整屏图像**常驻内存（DXGI 帧缓存），前端经 `http://snip.localhost/<token>/<monitor-id>` fetch 后 `createImageBitmap + drawImage` 绘底图；会话结束即释放会话 PNG，不落盘。贴图同协议供图：`http://snip.localhost/pin/<id>`，图像存 `PinStore` 内存 HashMap，窗口 Destroyed 即移除。

### 3.4 前端模块划分

```
src/
  overlay/            覆盖窗口页面（每显示器一个实例）
    OverlayApp.tsx    页面入口：加载冻结图、初始化画布、键鼠事件分发
    canvas.ts         渲染器：底图+遮罩+选区+标注全量重绘（纯函数式 draw(state)）
    geometry.ts       选区几何：手柄命中、resize/move、clamp、窗口命中（纯函数）
    annotations.ts    标注对象模型 + 各工具绘制器 + 马赛克采样（纯函数）
    Magnifier.tsx     放大镜（独立小 canvas + RGB/坐标文本）
    Toolbar.tsx       工具栏（工具/颜色/线宽/撤销/保存/取消/完成）
    TextInput.tsx     文字标注浮动输入框
    store.ts          zustand：phase、selection、tool、style、annotations[]、undo 栈
  settings/           设置窗口页面（热键录制、自启、保存目录）
  pin/                贴图悬浮窗页面（每张图一个独立 WebviewWindow，?pin=<id> 分流）
    PinApp.tsx        拖动/滚轮缩放/双击与 Esc 关闭/右键菜单（复制/保存/关闭）
    pinGeometry.ts    光标锚定缩放纯函数 zoomAt（物理像素，scale 钳制 0.1~10）
  ipc.ts              command 封装
```

状态机 `phase`：`selecting`（未定选区，悬停窗口识别/拖拽中）→ `selected`（选区已定，可调整/标注）→ `annotating`（某工具激活中，仍属 selected 的子态）→ 完成/取消销毁窗口。

### 3.5 标注数据模型
标注 = 不可变对象数组，按提交顺序渲染；撤销 = pop 最后一个对象后全量重绘。对象坐标一律为**画布物理像素坐标**（相对整屏，导出时平移裁剪）。

```ts
type Annotation =
  | { kind: 'rect'|'ellipse'; from: Pt; to: Pt; color: string; width: number }
  | { kind: 'arrow'; from: Pt; to: Pt; color: string; width: number }
  | { kind: 'pen'; points: Pt[]; color: string; width: number }
  | { kind: 'mosaic'; points: Pt[]; brushSize: number }   // 笔刷轨迹，方块冲压
  | { kind: 'text'; pos: Pt; text: string; color: string; fontSize: number }
```

- 矩形/椭圆/箭头/画笔：按下→拖动→抬起提交；拖动中实时预览（预览对象不入栈）。
- 马赛克：笔刷式轨迹，对源图按块（块边长 = max(8, round(10 × scaleFactor)) 物理像素）取块左上角像素色填充，形成像素化效果；只作用于选区内源图。
- 文字：点击落点出现输入框（多行，Enter 换行），点击输入框外或 Ctrl+Enter 提交栅格化；Esc 取消本次输入（不退出截图）。字号三档：14/18/24 逻辑 px × scaleFactor。
- 撤销：工具栏按钮或 Ctrl+Z，弹栈最后一个对象；无 redo。
- 导出合成：裁剪选区源图 → 依序绘制与选区相交的标注（坐标平移 -selection.x/y，canvas clip 到选区）→ PNG。

### 3.6 工具栏规格
- 位置：选区右下角下方 8 逻辑 px；贴近屏幕底边时翻转到选区上方；水平方向 clamp 进本屏。
- 布局（左→右）：矩形 | 椭圆 | 箭头 | 画笔 | 马赛克 | 文字 | 撤销 ‖ 贴图 | 保存 | 取消(×) | 完成(✓)。
- 选中绘图类工具（矩形/椭圆/箭头/画笔/文字）时工具栏上方展开第二行：8 色板（红 橙 黄 绿 蓝 紫 黑 白）+ 3 档线宽（细 2 / 中 4 / 粗 6 逻辑 px）。默认红、中档。马赛克无颜色/线宽，展开笔刷粗细三档。
- 撤销无对象时置灰；未选区时不显示工具栏。

## 4. 核心交互流程

### 4.1 触发与冻结
1. 热键 Pressed（或托盘"截图"、单实例二次启动）→ 若已有覆盖会话则忽略。
2. Rust 同步执行：`Monitor::all()` 逐屏 `capture_image()` 存临时 PNG；`Window::all()` 枚举窗口矩形（此刻覆盖窗口尚未创建，天然排除自身）。
3. 逐屏创建覆盖窗口：无边框、`always_on_top`、`skip_taskbar`、物理位置/尺寸 = 显示器 bounds，URL 携带 `monitor_id`。
4. 前端挂载 → 接收 `capture-start` 负载（imageUrl + windows）→ 加载底图画布首帧 → `overlay-ready` → Rust 将鼠标所在屏的窗口置前聚焦。
5. 任一环节失败：关闭已开窗口、清理临时文件、托盘气泡报错（见 §7）。

### 4.2 选区
- **窗口识别**（phase=selecting 且未拖拽）：鼠标悬停命中"包含该点的最小面积窗口矩形"，画蓝色高亮框；单击（按下+抬起位移 < 4 物理 px）即选中该窗口矩形（clamp 到本屏）。
- **拖拽框选**：按下位移 ≥ 4px 进入拖拽，实时画选区；抬起后若宽或高 < 2px 视为无效，回到 selecting。
- **调整**（phase=selected）：8 手柄（四角+四边中点，热区 8 逻辑 px）拖拽 resize；选区内部拖拽整体 move；全部 clamp 到本屏物理边界；最小 2×2px。
- 选区外按下拖拽：放弃旧选区（含其全部标注，不清空撤销栈以外的状态），回到 selecting 重新框选；选区外单击不取消会话。右键/Esc 才是取消。
- 遮罩：选区外覆盖 rgba(0,0,0,0.5)；选区边框 1px 亮色 + 手柄小方块。

### 4.3 放大镜与尺寸
- selecting 阶段：跟随鼠标的放大视图（约 120×120 逻辑 px，源图 8×  nearest-neighbor 放大）、中心十字线、下方显示 `RGB(r,g,b) #HEX` 与 `(x, y)` 坐标；贴边自动翻转方位。
- selected 阶段：选区左上角外侧显示 `W × H`（物理像素）标签；放大镜隐藏。

### 4.4 完成 / 保存 / 取消
- **完成**（✓ / Enter / 双击选区内部）：合成 PNG → `copy_image` → 成功后 `close_overlays`；失败则覆盖窗口内 toast 报错、保留会话。
- **保存**（工具栏保存按钮）：dialog 默认文件名 `Screenshot_YYYYMMDD_HHMMSS.png`、默认目录 = 配置的保存目录（初始为系统图片目录）→ `save_image` → 成功后关闭会话；取消对话框则留在会话。保存不自动复制剪贴板。
- **取消**（Esc / 右键 / ×）：文字输入中 Esc 先退出输入；否则直接 `close_overlays`，不写剪贴板。
- 双击判定不得与手柄/工具栏点击冲突（工具栏与手柄事件 stopPropagation）。

## 5. 多显示器与 DPI
- 每屏独立窗口、独立画布；选区与标注不跨屏。
- 画布 backing store = 显示器物理像素；CSS 尺寸 = 物理 / scaleFactor；`ctx.setTransform(scaleFactor,0,0,scaleFactor,0,0)` 后以逻辑坐标绘制 UI 元素（边框、手柄、文字），底图与标注以物理坐标绘制。鼠标事件 `clientX/Y × scaleFactor` 转物理坐标。
- scaleFactor 取自 xcap monitor 信息，与 Tauri 窗口 scale 交叉校验，不一致时以 xcap 为准并记录日志。
- 窗口定位用物理坐标（Tauri `PhysicalPosition/PhysicalSize`），避免二次缩放。

## 6. 常驻、设置与配置
- 启动：无主窗口，仅托盘；单实例插件保证唯一进程，二次启动参数触发截图。
- 托盘菜单：截图（显示当前热键）、设置、开机自启（勾选项）、退出。
- 配置文件：`%APPDATA%\screen-snip\config.json`
  ```json
  { "hotkey": "Alt+A", "autostart": false, "saveDir": "<系统图片目录>" }
  ```
- 热键修改：设置窗口内"按下新组合键"录制框 → `set_config` → Rust 先注册新键、成功后注销旧键；注册失败（被占用）保留旧键并提示"热键被其他程序占用（如微信），请更换"。
- 启动时注册失败同样托盘提示并自动打开设置窗口。
- 开机自启：tauri-plugin-autostart，开关即写配置并调用 enable/disable。

## 7. 错误处理
| 场景 | 行为 |
|---|---|
| 截屏失败（某屏/全部） | 全部失败：托盘气泡"截屏失败"，不开窗；部分失败：仅开成功屏，日志记录 |
| 热键被占用 | 注册失败检测 → 托盘提示 + 打开设置；不静默 |
| 剪贴板写入失败 | 覆盖窗口 toast"复制失败，请重试或保存"，会话保留 |
| 保存失败（权限/路径） | toast 报错，会话保留 |
| 前端加载底图失败 | 该屏窗口显示错误占位并提供"关闭"，Esc 可退出全部会话 |
| 覆盖会话中再按热键 | 忽略（防重入） |
| 进程退出/崩溃残留临时 PNG | 下次启动清理 `%TEMP%\screen-snip\` |

日志：Rust 侧 tracing 写 `%APPDATA%\screen-snip\logs\`（按天滚动，保留 7 天），记录触发耗时、DPI 校验、失败原因。

## 8. 测试策略
- **Rust 单测**：窗口命中（最小包含矩形、边界点）、配置序列化/默认值、热键字符串解析。
- **前端 vitest（纯函数）**：geometry（手柄命中、resize 八方向、clamp、最小尺寸）、annotations（撤销栈、导出裁剪坐标平移）、马赛克采样块色正确性、工具栏翻转定位。
- **手工验收清单**（本地真实启动，逐项过）：
  1. Alt+A 冻结画面，画面与按下瞬间一致
  2. 悬停窗口高亮、单击选中；拖拽框选；8 向调整与移动；贴边 clamp
  3. 放大镜像素/RGB/坐标准确；尺寸标签正确
  4. 六种标注 + 颜色/线宽切换 + 撤销逐个回退
  5. ✓/Enter/双击复制到剪贴板（粘贴到画图/微信验证）；保存 PNG 内容含标注且仅选区
  6. Esc/右键取消；文字输入中 Esc 两段退出
  7. 双屏不同缩放（100%/150%）坐标准确、各屏独立截图
  8. 微信运行时热键冲突提示；设置改键生效；开机自启开关生效
  9. 托盘退出干净、无残留临时文件
- UI 正确性以手工验收为准（自动化测试只覆盖纯函数与 Rust 逻辑）。

## 9. 项目结构与交付
```
screen-snip/
  src/                  React（overlay / settings / ipc）
  src-tauri/
    src/
      lib.rs            Builder 组装、插件注册、单实例
      capture.rs        各屏并行截屏（DXGI 优先/GDI 回退）+ PNG 编码 + 窗口枚举
      dxgi.rs           DXGI Desktop Duplication 常驻采集 + 设备/帧缓存 + 预热泵帧
      display_watch.rs  WM_DISPLAYCHANGE 拓扑监听：防抖后主动重建覆盖窗与 DXGI 预热
      overlays.rs       覆盖窗口创建/关闭/焦点
      pins.rs           贴图：选区裁剪 + PinStore 内存 store + 主线程建置顶窗
      clipboard.rs      arboard 写图
      config.rs         配置读写 + 热键注册管理
      tray.rs           托盘菜单与事件
      commands.rs       Tauri command 汇总
    tauri.conf.json     NSIS bundle、asset scope、窗口按需创建（无静态主窗口）
    icons/
  docs/superpowers/specs/   本设计文档
  .qoder/               中文使用/架构文档（实现完成后交付，默认不提交）
```
- 打包：`npm run tauri build` → NSIS 安装包 + 绿色 exe（bundle targets: nsis；绿色 exe 直接取 release 产物）。
- 验收环境：Windows 11 本机，双屏/高 DPI 场景按 §8 清单实测。

## 10. 风险与对策
| 风险 | 对策 |
|---|---|
| 4K 屏全屏 Canvas 重绘性能 | 全量重绘仅在状态变更时执行（非 rAF 循环）；底图用离屏 canvas 缓存，遮罩/标注分层合成 |
| WebView2 全屏窗口首帧延迟导致"闪桌面" | 窗口创建时先隐藏，`overlay-ready` 后 show + focus |
| xcap 对独占全屏游戏截屏黑屏 | 已知限制，文档注明；不在本期解决 |
| 热键与微信冲突 | 注册失败检测 + 引导改键（§6） |
| Tauri 物理/逻辑坐标换算错误 | §5 单一换算规则 + 双屏手工验收项 |
## 11. 实现偏差记录（2026-11-23 开发完成后回写）
开发与实测过程中与原设计的偏差，以及必须保留的工程约束：

| # | 偏差/约束 | 原因 |
|---|---|---|
| 1 | 覆盖窗创建统一经 `run_on_main_thread` 投递 | Windows 下 WebView2 窗口只能在主线程创建；单实例回调、全局热键回调均运行在非主线程，直接建窗会导致窗口隐藏且前端不执行 |
| 2 | 托盘程序需拦截 `RunEvent::ExitRequested` 并 `prevent_exit()`（仅 `code: None`，即关窗触发；程序化退出见 #17） | Tauri 默认"所有窗口关闭即退出"，关闭覆盖窗会把整个应用连带退出，托盘无法常驻 |
| 3 | 覆盖窗以 `visible(false)` 创建，前端首帧渲染完成后调用 `overlay_ready` 再 show | 避免"先白屏/先桌面再冻结画面"的闪烁；多屏下等全部就绪再按鼠标所在屏聚焦 |
| 4 | 截屏会话必须在建窗循环**之前**写入 Rust 状态 | 首个窗口的 webview 可能在建窗循环结束前就调用 `get_capture`，否则报"截屏会话不存在" |
| 5 | 错误提示改用系统 message dialog（tauri-plugin-dialog） | Tauri 2 无托盘气泡 API，且对话框不依赖窗口存在 |
| 6 | 新增 `frontend_log` command | 前端无控制台可看，埋点统一写入 tracing 日志（`%APPDATA%\com.wanghuijun.screensnip\logs\`） |
| 7 | `tauri` crate 必须显式启用 `protocol-asset` feature | 与 `tauri.conf.json` 的 `assetProtocol` 配置联动，缺省时构建脚本直接报错（后续见 #15：已改用内存协议并移除该 feature） |
| 8 | Vite 8 的 `build.minify` 使用 `"oxc"` | Vite 8 不再内置 esbuild，`"esbuild"` 会在 renderChunk 阶段报 `Cannot find package 'esbuild'` |
| 9 | 设置窗口 `hotkey-failed` 事件由 `set_config` 回滚后广播 | 改键失败时回滚为旧热键并让设置页显示错误横幅，避免静默失败 |
| 10 | 截图 `<img>` 必须设置 `crossOrigin = "anonymous"` 再指向 `convertFileSrc` | asset 协议图跨域会污染画布，放大镜 `getImageData` 与导出 `toDataURL` 抛 SecurityError；异常发生在 React 渲染期，会卸载整棵树导致覆盖窗纯黑（整屏黑屏故障的根因）。`pixelColor` 另加兜底，读像素失败时降级为黑色采样 |
| 11 | 覆盖窗改为启动后约 300ms **预建并常驻隐藏**，热键唤起只复用不新建；截屏在后台线程并行执行（`std::thread::scope` 各屏并行截屏+PNG 编码），完成后经 `run_on_main_thread` 回主线程派发 | 原"热键即建窗"模型下每次触发都要承担 WebView2 初始化（实测约 2s），双屏串行截屏+编码再叠加近 3s；常驻后热键路径只剩截屏与渲染。显示器插拔/分辨率变化时 `ensure_windows()` 按当前拓扑销毁多余窗、补齐缺失窗 |
| 12 | 会话改为**事件驱动 + 全就绪统一显示**：`emit_to(overlay-N, "capture-start", N)` 通知各屏，前端 `listen` 按 payload 过滤自己的屏；新增 `pending_capture` 补偿"事件早于监听注册"的冷启动竞态；全部窗口 `overlay_ready` 后才统一 `show()`，Rust 侧另有 3s 超时显示兜底 | 原实现各窗渲染完各自 show，双屏先后相差 250~1900ms；统一显示保证多屏同帧出现。JS `listen` 是全局监听，不过滤会重复处理别屏事件。`shown` 标记避免超时兜底在正常显示后再误报 |
| 13 | 窗口枚举不再用 `xcap::Window`（其 x/y/w/h 是**客户区** `rcClient`，且无 Z 序），改为自行 `EnumWindows`：按 Z 序（顶层在前）回调，取 `DWMWA_EXTENDED_FRAME_BOUNDS` 外框，过滤自身进程/最小化/隐形（cloaked）/Progman·WorkerW；前端按屏幕裁剪后**取首个命中**，不再用"最小面积"猜测 | 客户区矩形不含标题栏，高亮框内缩错位；WorkerW 是整屏桌面宿主，会被当作窗口命中导致空桌面出现整屏绿框；"最小面积"会命中被遮挡的小窗口，表现为绿框随机出现在无关位置 |
| 14 | 窗口过滤规则按"可交互"而非"有标题"：**保留无标题工具窗**（应用内弹窗/下拉面板多为 `WS_EX_TOOLWINDOW` 且无标题），改为过滤 `WS_EX_TRANSPARENT` 输入透明层、DuiShadowWnd/water_mask_wnd 阴影遮罩、短边 < 8px 的系统辅助窗，以及 `LAYERED + NOACTIVATE + TOOLWINDOW` 且覆盖整屏的叠层（NVIDIA Overlay 等） | 早期按"工具窗且无标题"过滤会漏掉 App 内悬浮面板/弹窗；但这些辅助窗口若放开又会造成整屏绿框，必须按输入透明性与整屏叠层特征区分 |
| 15 | 截屏图片改为**内存 PNG + `snip://` 自定义协议**（`http://snip.localhost/<token>/<monitor-id>`），移除临时文件与 `protocol-asset`；`capture-start` 事件负载直接携带 `imageUrl + windows`，删除 `get_capture`/`get_window_rects` 两条命令；前端底图/动态层 canvas 分层，指针更新经 rAF 合并 | 临时文件 I/O 与两次 invoke 往返在热路径上合计约 40~100ms；协议按会话 token 提供内存字节并回 CORS 头，预热后事件到达→拿到数据 3ms、端到端 164~280ms。分层重绘避免每次 pointermove 全屏重绘底图（4K 时每帧省去一次大图 drawImage） |
| 16 | 新增**挂载握手**：前端 `listen` 注册成功后 invoke `overlay_mounted`，Rust 记录每屏挂载态；热键触发时先完成截屏（冻结按下瞬间），再等待全部屏挂载（上限 4s）才派发 `capture-start`。就绪超时改为**取消会话 + 销毁重建覆盖窗 + 弹窗提示**，不再强制显示。覆盖窗创建时加 WebView2 参数 `--disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --disable-features=…,CalculateNativeWinOcclusion`；预热改为启动事件循环后立即执行 | 冷启动热键早于预热完成时，窗口创建与事件派发相隔仅 10ms，某屏 WebView2 尚未执行 JS，事件丢失后该屏永远无法初始化；原超时兜底强制显示无前端内容的窗口，导致会话无法 Esc 退出、再按热键被"已有会话"拦截而卡死。挂载握手把"派发→监听"时序反转，超时路径改为自愈重建 |
| 17 | 托盘"退出"失效修复：`ExitRequested` 只在 `code: None`（用户关闭全部窗口）时 `prevent_exit()`；托盘退出经 `app.exit(0)` 触发 `code: Some(0)`，直接放行并记录日志 | 原实现无条件拦截，连程序化退出也一并阻止，表现为托盘"退出"点击无反应、进程只能从任务管理器结束 |
| 18 | 采集改 **DXGI Desktop Duplication 优先 + 常驻 duplication + PNG 帧缓存**（`dxgi.rs`：按桌面坐标匹配适配器/输出 → 该适配器上 `D3D11CreateDevice` 按 LUID 缓存复用（冷建 130~170ms）→ `DuplicateOutput` 常驻（启动预热提前创建）→ 热键时 `AcquireNextFrame(0)` 非阻塞：`LastPresentTime != 0` 则 staging 拷贝 + PNG 编码入缓存；`WAIT_TIMEOUT`/仅指针帧复用缓存 PNG；缓存空（静止桌面冷启动）或 ACCESS_LOST/HDR 非 BGRA8/旋转屏尺寸不符时回退 xcap GDI）。**PNG 载荷保留**：`snip://` 供 `image/png`，前端 `fetch + createImageBitmap + drawImage` | 2026-12-03 实机：GDI BitBlt 44~99ms 是端到端最大头；DXGI 热态拷贝+编码 13~21ms。原始 RGBA 直供被实测否决（#20）：WebView2 投递大 body 仅 ~70-150MB/s，24MB RGBA 需 160-400ms，PNG 压到 ~1MB 后 fetch+解码 19~36ms。常驻 PNG 缓存使静止桌面重复截屏零编码，常驻内存 ~1MB/屏（而非 RGBA 24MB）。热态端到端实测 57~66ms |
| 19 | **新建 `DuplicateOutput` 的首帧在静止桌面上是全零空占位帧**（`LastPresentTime=0, AccumulatedFrames=0`），不得当作真实画面；修复为常驻 duplication + 最后有效帧缓存（OBS/FFmpeg 同源），duplication 创建移入启动预热，让空帧期在用户按热键前度过 | 2026-12-03 视觉验收发现调试 PNG 全 (0,0,0,0)（预览呈纯白）；同进程 GDI 对照图正常，排除会话/沙箱因素。微软文档不保证首帧携带桌面图像。教训：**性能验收必须先验证画面内容正确**——空帧的编码/传输极快，会在空帧上测出虚假达标（本轮曾误测 45-50ms） |
| 20 | 回环 HTTP 供图方案否决：tiny_http 0.12 的 1KB BufWriter + 不设 TCP_NODELAY 吞吐塌陷 ~30MB/s；改手写 std::net HTTP（set_nodelay + 整块 write_all）后服务端 3-5ms、curl 16MB 18ms，但 WebView2 fetch 仍 230-996ms——瓶颈在 WebView2 网络服务→渲染进程投递路径（~70MB/s），比 snip 自定义协议（~150MB/s）更慢；Tauri invoke 同走自定义协议 fetch，无法绕过 | 载荷大小是唯一杠杆：PNG Fast/Sub 无损压缩 24MB→~1MB。`pixels.rs` 回环服务已删除 |
| 21 | `profile.release` 改 `lto = "thin" + codegen-units = 16`（保留 opt-level=3/panic=abort/strip）；cargo 直建必须带 `--features tauri/custom-protocol` | rustc 1.99.1（LLVM 23.1.1）对本代码 fat LTO + CGU1 确定性崩溃（STATUS_ACCESS_VIOLATION / STATUS_HEAP_CORRUPTION 0xc0000374），thin+16 为已验证上限。漏 custom-protocol feature 时 release exe 加载 devUrl（localhost:1421）而非内嵌前端，前端 JS 全沉默；`npm run tauri build` 自动带该 feature |
| 22 | 前端挂载时预热 canvas 尺寸与 2d 上下文（`fillRect(0,0,1,1)`） | 首帧 drawImage 冷启动（上下文创建 + GPU 上传路径）实测 45ms；移入挂载阶段后首帧 paint 0-1ms |
| 23 | **显示器拓扑变更主动预热**（`display_watch.rs`）：隐藏顶层窗口接收 `WM_DISPLAYCHANGE` 广播，`SetTimer` 400ms 防抖后经 `overlays::refresh()` 重建覆盖窗 + `dxgi::warmup` 重预热；预热升级为 `prime_output`——`AcquireNextFrame(100)` 泵帧直到真实 present 入缓存（3s 截止，ACCESS_LOST 逐出重建一次），启动与拓扑变更都执行；截屏会话进行中跳过重建 | 2026-12-04 日志实锤：闲置后显示器休眠唤醒（DP 深度睡眠断连）使 HMONITOR 变化（196781→4920502→1971750→17044965），覆盖窗按 HMONITOR 键控只能在热键时新建，WebView2 冷挂载 4~9s（两次"等待覆盖窗挂载超时"，用户连按两次热键才出画面），第二次触发才快；同时 duplication ACCESS_LOST/重建空首帧回退 GDI 多花 100~190ms。把重建与泵帧移到拓扑变更时刻后，热键路径恢复全 DXGI 热态（实测触发→统一显示 ~80ms）。消息-only 窗口收不到广播，必须普通顶层窗 |
| 24 | **贴图钉图基础版**（`pins.rs` + `src/pin/`）：每张图一个独立 WebviewWindow（label `pin-<id>`，`index.html?pin=<id>` 分流），无边框/置顶/跳过任务栏/带阴影，`visible(false)` 创建、img onLoad 后 show；图像仅内存（PinStore），Destroyed 事件即释放。缩放为光标锚定纯函数 `zoomAt`（物理像素，0.1~10 钳制），窗口逻辑尺寸=物理÷dpr。复制/保存复用截屏现有前端通道（canvas→copyRgba 二进制 IPC；fetch→base64→saveImage）。**`pin_selection` 必须 `#[tauri::command(async)]`**：Tauri 2 非 async 命令在主线程执行，而该命令内部 `run_on_main_thread` 建窗并阻塞等结果，同步版会自等死锁（5s 超时）。capabilities 需覆盖 `pin-*` 并显式授予 set-size/set-position/show/close/start-dragging（不在 core:default 内） | 2026-12-04 用户需求，方案 A（独立窗口）经确认；钉原始选区不含标注、仅内存不跨重启。建窗复用约束 #1（主线程）；贴图窗口不受 close_overlays/ensure_windows 影响（均按 `overlay-` 前缀过滤） |
| 25 | **全部 WebviewWindow 必须共用同一套 `additional_browser_args`**（`overlays::WEBVIEW_BROWSER_ARGS`，覆盖窗/贴图窗/设置窗统一引用） | wry 0.57 为每个窗口独立创建 CoreWebView2Environment；同一用户数据目录下已存在异参环境时，后建窗报 `0x8007139F ERROR_INVALID_STATE`（2026-12-04 贴图建窗实测）。设置窗自 #16 引入自定义 args 后同样潜在失效，一并修复 |
| 26 | 贴图拖动改为**移动超 3 逻辑 px 阈值后才 `startDragging()`**（pointerdown 仅记录起点，pointerup 清除） | pointerdown 立即 startDragging 会进入 OS 模态拖动循环，吞掉后续 click/dblclick，双击关闭失效（2026-12-04 实测）；纯点击不触发拖动循环，双击事件保留 |

验收注意：Windows 锁屏（LockApp 前台）状态下，覆盖窗虽然已显示但被锁屏挡住，桌面截图类验收必须在解锁会话中进行。
