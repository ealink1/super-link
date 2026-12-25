# SuperLink 官网

SuperLink 的官方静态站点，部署在 <https://ealink1.github.io/super-link/>。采用原生 HTML / CSS / JavaScript，无第三方运行依赖。

```sh
npm run check   # 语法、数据源筛选、页面资源和锚点检查
npm run build   # 生成 dist，自动清理旧输出
npm run dev     # 本地开发，http://127.0.0.1:4173
npm run preview # 在同一端口预览 dist
```

需要 Node.js 20 或更新版本。可用 `PORT=4180 npm run dev` 指定端口。

## 内容与交互

- SQL / Shell / Note 工作区演示，支持方向键、Home、End 切换；展示内容是界面示意，并非应用截图。
- 37 类数据源入口的分类及名称搜索。
- 下载按钮读取 GitHub Releases 的最新版本，并按系统与芯片架构匹配安装包；API 不可用时回退到 Releases 页面。
- macOS 一键安装命令，以及安装说明。
- 原生 FAQ 折叠、响应式导航、QQ 社区二维码弹窗与群号复制。
- 尊重减少动态效果的系统设置，提供跳转主内容、键盘焦点和标签页语义。

产品能力、平台支持和验证边界以仓库 [README](../README.md) 和最新发行版本为准。

## 部署

推送到 `main` 后，`.github/workflows/pages.yml` 会自动运行 `node site/tools/build.mjs` 并把 `site/dist` 发布到 GitHub Pages。也可以手动运行该工作流。

## 资源与署名

品牌图标、QQ 二维码与数据库图标取自 SuperLink 仓库，详见 `UPSTREAM.md`。未复用 OpenIDEA 的源代码、标志或截图。
