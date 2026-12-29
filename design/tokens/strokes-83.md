# 截图压感笔触

用户指定 [Stitch 项目](https://stitch.google.com/projects/8893181805309648646) 内的两个交互演示。已存档 [玉米金荧光笔](../reference/strokes-83/marker.html) node_18260098944758433449 和 [蘸水笔](../reference/strokes-83/pen.html) node_3552737154970827086。工具条沿用 [Stitch 集成规范](../reference/strokes-83/tokens-72567d110e014f6cb23e36be8bfd39fc.html)。

|属性|荧光笔 H|蘸水笔 B，兼容 P|
|---|---|---|
|颜色|FACC15、FF9EC7、4ADE80、38BDF8|1E1B2E、EC4899、E11D48、2563EB|
|三档笔宽，逻辑像素|12–20、16–28、22–38|1–5.5、1.6–11、2.4–17.5|
|笔尖|−22° 平头，圆角 2，厚度至少 5|圆形笔尖，二次曲线，压力指数 1.25|
|鼠标初压、前值权重|0.48、0.72|0.42、0.68|
|Shift|锁定起点纵坐标|鼠标压力向 0.92 收敛|

主栏 670 × 40，原工具间距 36，新增 [ink_highlighter](https://github.com/google/material-design-icons/blob/master/symbols/web/ink_highlighter/materialsymbolsoutlined/ink_highlighter_24px.svg) 位于画笔后。按标注表，荧光笔中心 X 为 221，按钮 30 × 30。属性栏 424 × 32，右对齐，间隔 8。图中标注的滑杆位置为 X 346–418，未给右侧数值留足宽度，悬停和拖动时用标签区显示倍率。默认标准笔尖与 1.0 倍，增量 0.1。

对照使用原演示的指针事件与白底画布。运行 scripts/visual/brush-reference.cjs 需要 playwright-core 与 Chromium。原稿使用浏览器画布，程序使用 Rust 像素合成。测试序列为 76 个合成数位笔采样点，同一轨迹分别由浏览器与 Windows 原生编辑器回放。工具栏和演示页面用途不同，笔触指标仅覆盖画布。参考文件和哈希见 [SHA256SUMS](../strokes-83/SHA256SUMS)。
