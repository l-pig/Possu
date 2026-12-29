# Possu 小猪专属截图指针系统 (L-Pig)

用户选定 [Stitch 项目 8893181805309648646](https://stitch.google.com/projects/8893181805309648646) 中的 node_2826519927740012558。[T101 新版源文件](../reference/cursor-101/stitch.html) 含 20 个 SVG 和独立热点。模拟指针为 32 × 32 CSS 像素，阴影为 0 2px 3px rgba(30, 27, 46, 0.28)。四边各加 8 个逻辑像素用于容纳阴影，热点同步偏移，表中为原稿坐标。

|状态|原稿 ID（省略 possu-）|热点|
|---|---|---|
|新建选区|aim|16,16|
|窗口探测、工具按钮|ear-arrow|6,4|
|拖动、标注端点|trotter-move|16,16|
|选区八个控制点、标注四角|tail-resize-nwse / nesw / ns / ew|16,16|
|不可用的撤销、重做、无效颜色确认|forbidden|16,16|
|矩形、椭圆、箭头、步骤|shape / arrow / stamp|9,9|
|文字和数值输入|text|15,16|
|L-Pig 蘸水画笔（小猪鼻尾冠）|pen|4,28|
|荧光笔|highlighter|5,27|
|橡皮擦|eraser|6,25|
|测距|ruler|10,10|
|长截图|scroll|6,4|
|马赛克|mosaic|16,16|
|色板取色|eyedropper|5,27|

T86 已启用 [橡皮擦](eraser-86.md)。T89 已启用北欧木尺测距。T90 已启用卷尾滚动长截屏，保留 record 原稿。选区外仍可重新框选。按 C 直接复制像素色值的快捷键行为保持不变。

用 playwright-core、Chromium 和 pngjs 在仓库根目录执行 `node scripts/visual/cursor-assets.cjs` 编译资源。按 100%、125%、150%、175%、200%、250%、300%、400% 排列，每档按表对应的代码枚举依次写入长度、热点和 PNG。异形缩放使用就近档位。仅截图进程临时加载资源。

Stitch 文件接口未提供完整页面截图。原始 HTML 的 SVG 和阴影在 Chromium 白底渲染，100% 与 200% 的对照画布各为 240 × 144 和 480 × 288，Windows 原生 DrawIconEx 输出同尺寸画布。两组均只对比指针本身，参考哈希见 [SHA256SUMS](../cursor-82/SHA256SUMS)。
