# Possu 截图橡皮擦

[Stitch 工具条项目](https://stitch.google.com/projects/4476854482248790434) 的[首版规格](../reference/eraser-86/tokens-41e870e7cca2412caf5623c03daade76.html)及[范围文字修订](../reference/eraser-86/tokens-5c232572e2d947abb7486c01a719099e.html)。[原版 L-Pig 指针](../reference/cursor-pig/stitch.html)使用 possu-eraser，热点为 (6, 25)。

- 主栏 706 × 40，荧光笔右侧的 Material Symbols ink_eraser 中心横坐标为 257。快捷键 E。
- 属性栏 438 × 32，右对齐。小、中、大对应 12、24、40 px，默认 24 px，滑杆在 8–64 px 之间线性调节。右侧 108 px 显示“仅擦除画笔/荧光笔”。
- 以热点为圆心预览，填充 #FF7EB6，不透明度 16%，虚线边缘为 #E11D74。预览和工具栏不参与导出。
- 按下到松开为一次操作。擦除范围随原笔迹移动，保留原图、马赛克及其他标注。擦空不清除重做记录。

[窗口实测](../eraser-86/after/capture-eraser-client.png) · [选区检查](../eraser-86/selection.json) · [visual-v3 回归](../eraser-86/metrics.json) · [参考文件校验](../eraser-86/SHA256SUMS)
