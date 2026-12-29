# 截图编辑器

来源为 Possu Stitch 项目 4476854482248790434，原始状态 82fd5395a21a408c97c332c683039140，交互补稿 f30bc32436134df3a8ff68bc40a0e6f5。见 [初稿](../prototypes/capture.html) 和 [补稿](../prototypes/capture-edit.html)。基准哈希列于 reference/v3/SHA256SUMS。原稿输出 2560 × 2048，原始 DPI 未确认。

- 选区外 rgba(15,23,42,0.45)，选区边框 #2563EB 1.5px，8 个 8px 方形手柄。GDI 整数线宽取 2px。
- 尺寸提示 24px 高，12px 等宽文字。放大镜 120px，显示颜色和坐标。
- 标注线宽 2、4、6px，颜色 #EF4444、#2563EB、#F59E0B、#10B981、#0F172A。
- 补稿主条高 40px，距选区底部 16px，左侧六点移动手柄。次条高 28px。标注选中态含 4 个 8px 圆形控点，支持删除及修改样式。
- 实窗采用系统字体和 Segoe MDL2 Assets，工具条为不透明绘制。原稿磨砂、投影、图标及高 DPI 一致性待验。

### f30bc32436134df3a8ff68bc40a0e6f5 实际 HTML 与原图复核

补稿 HTML 优先于上一轮文字摘要。逻辑画布 1280 × 1024，原图 2560 × 2048。选区为 (220,252) 840 × 520，原图中的标尺是逻辑尺寸，PNG 导出保留物理像素。主条 634 × 40，右下内收 16，次条 223 × 32，靠右且间隔 8。删除浮条约 181 × 32，居中置于标注上方。色板和粗细在左，删除在右。工具使用 Material Symbols Outlined，底色 95% 白，按稿实现近似模糊和投影。等宽标签使用进程内 JetBrains Mono，许可在 assets/fonts。Windows 中文字体、阴影、边缘抗锯齿和模拟放大镜数据尚有差异。

复测使用 scripts/visual/capture-scene.cjs。安装 playwright-core、@material-symbols/svg-400@0.51.0、@fontsource-variable/inter、@fontsource-variable/jetbrains-mono、@fontsource-variable/noto-sans-sc，使用 CHROMIUM 指定 Chromium 路径。以 Stitch HTML 所引用的 Tailwind 脚本本地文件为参数运行 node scripts/visual/capture-scene.cjs /path/to/tailwind.js。只渲染虚构应用背景与测试文本，不包含编辑器及标注。Windows 上执行 cargo test --locked -p possu-capture --release -- --ignored stitch_scene，随后从工作区根目录运行 visual-v3 compare design/reference/v3/capture-edit.png target/capture-client.png。该测试在模拟 192 DPI 的实窗中运行，WM_PRINTCLIENT 输出完整客户区。target/capture-frame.png 另存同帧缓冲供核验。常规单元测试不依赖浏览器。

### T23 步骤指向

Stitch 项目 4476854482248790434 的 [初稿](../prototypes/capture-arrows.html) 33c10d985d0c40d0a7c68aaf89044107 中编号被工具条遮住，采用 [避让稿](../prototypes/capture-target.html) a665163f24064674aaabd52a01777a57。原始 PNG 及 SHA256 另存 reference/v3。继续使用 1280 × 1024 浅色虚构 API 控制台，物理 2560 × 2048，实窗复测按 192 DPI，源设备 DPI 未知。沿用前稿字体、色板、2/4/6px 线宽与 8px 圆形控点。属性栏高 32px，距选区下沿 12px，主栏高 40px，间隔 8px，右端对齐。空间不足时上移，满屏可拖动。短线小于 48px 时优先将浮条移到编号背向目标的一侧。普通步骤单击放置，拖出圆标后指向目标。显式带箭头模式下单击也会生成一条可调整的指向线。用 V 选中后编辑。线条与编号一起导出，浮条和锚点不导出。

沿用前述 Windows stitch_scene 实窗测试，当前指向步骤 2 并悬停 N，比较命令为 `visual-v3 compare design/reference/v3/capture-target.png target/capture-client.png`。当前测试使用前稿同场景应用背景。放大镜读取实际像素，马赛克按内容计算。

### T25 自定义颜色与数值调节

Stitch 项目 4476854482248790434，画面 8f546678ab8949cab1996912841c4623。[原图](../reference/v3/capture-picker.png) · [HTML](../prototypes/capture-picker.html)。浅色 1280 × 1024 测试应用，右侧选择器延伸至 1296，原始 PNG 2592 × 2048，实窗按 192 DPI 验证，原稿设备 DPI 未知。沿用 T23 字体和主条。面板 224 × 274，内边距 12，圆角 12，色板 198 × 112，色相条高 10，字号 10–11。颜色使用 HSV 和 24 位 RGB 相互转换。默认宽度 W 为 2，范围 1–24 逻辑像素。箭头头部长度 clamp(8 + 2.2W, 10, 56)，翼展 clamp(6 + 1.8W, 8, 44)。短箭头等比缩小以适应实际长度，编号白边独立于线宽。

复测沿用 T21 的浏览器依赖，运行 `node scripts/visual/capture-scene.cjs /path/to/tailwind.js --picker` 生成虚构应用背景，再在 Windows 运行 `cargo test --locked -p possu-capture --release -- --ignored stitch_picker`。执行 `visual-v3 compare design/reference/v3/capture-picker.png target/capture-picker-client.png`，保留完整客户区和原始基准。

### T26 · 截图编辑器样式优化

[Stitch 项目](https://stitch.withgoogle.com/projects/4476854482248790434) 画面 e3a54b2d775942aca4da5e1c7b6f688b，[HTML](../prototypes/capture-refined.html) 与 [原图](../reference/v3/capture-refined.png)。源设备 DPI 未知。沿用 T25 相同浅色虚构应用与选区，原始画布 2592 × 2048，测试客户区模拟 192 DPI。复测沿用 T25 背景生成与 stitch_picker，改用 `visual-v3 compare design/reference/v3/capture-refined.png target/capture-picker-client.png`。

尺寸以 Stitch 实际 HTML 和 PNG 为准。主条 634 × 40，属性条在步骤模式下 481 × 32，两者右对齐。主条使用白底和 #CBD5E1 边，属性条使用 #F8FAFC 底和 #E2E8F0 边。选中步骤的深色浮条 241 × 36，删除图标 #FCA5A5。数值框 74 × 28，右侧 18 宽微调区，焦点描边 #2563EB。面板为 224 × 339，折合原稿左上角 (1072,473)。色板 198 × 112。Stitch 文字概要提到的居中工具条与 240 宽面板和实际生成稿不同。使用 Microsoft YaHei UI 与 JetBrains Mono。颜色由实际 HSV 转换计算，保留色相条全色域和真实指示位置。当前稿的固定 #0072FF 色板端点与给定色相 221.2° 存在差异。

### T28 矩形与椭圆

Stitch 项目 4476854482248790434。矩形 d1f4a23afa0e419496602792b7ed819f，椭圆 b0f5e14448f646539687a0f9376336c9。以离线 HTML 与原始 PNG 实际渲染为准，浅色桌面 2560 × 2048，192 DPI，选中红色 2 px 图形，色板关闭。物理坐标为浮条 (1072,760) 416 × 72，属性条 (1602,1568) 518 × 64。逻辑尺寸为浮条 208 × 36，线宽框 53 × 24，属性条 259 × 32，线宽框 75 × 28。浮条 #1E293B，属性条 #F8FAFC，锚点直径 10 白底蓝边 #2563EB。复用 T27 Inter 和 Noto Sans SC 字形。

### T29 贴图生成态

项目 4476854482248790434，屏幕 1f7f1c39edb540bca2429cf4805206f3。[HTML](../prototypes/capture-pin.html) · [PNG](../reference/v3/capture-pin.png)。纯白桌面 2560 × 2048，192 DPI，白色贴图逻辑坐标 (280,226)，尺寸 840 × 520。生成时 #2563EB 1 px 蓝框，阴影 0 12px 32px 和 0 2px 8px，颜色 #0F172A，透明度 14% 和 8%。右上提示 91 × 24，圆角 6，背景 #1E293B 92%，字号 11，原稿 Inter / Microsoft YaHei UI / Segoe UI，实窗使用 Segoe UI。按 Stitch 交互说明，2.5 秒后淡出至 1 px 深色内层与 1 px 浅色外层，贴着屏幕边界的边线内收。

### T30 已提交文字原位编辑

项目 4476854482248790434，屏幕 fa00d68a98ee4892beef4e29101e27c6。[原稿](../reference/v3/capture-text.png) · [HTML](../prototypes/capture-text.html)。2560 × 2048、192 DPI 浅色虚构桌面，选区逻辑 840 × 520，文字框左上角相对选区 (120,380)。检查文字为 #EF4444、20 px、Microsoft YaHei UI，Stitch 指定字重 600，Windows GDI 使用粗体匹配。编辑框和 2 px 输入光标使用 #2563EB。上方 #1E293B 浮条逻辑尺寸 216 × 32。下方字号框和色板复用图形属性条。

### T31 普通步骤

项目 4476854482248790434，屏幕 b645f57d198c499b80764c0694cd1849。[原图](../reference/v3/capture-plain.png) · [HTML](../prototypes/capture-plain.html)。2560 × 2048，192 DPI，普通蓝色编号 2 圆心 (1916,1364)。普通状态属性条逻辑宽 363，模式区 91 × 28，深色浮条 274 × 36。「带箭头」使用 11 px 文字，四角锚点直径 10，选框默认 38 × 38。
