# Pi GPUI

[octet](https://github.com/skaft-software/octet) 编程智能体的原生桌面客户端，用 Rust 和 [GPUI](https://www.gpui.rs)（Zed 编辑器使用的 UI 框架）编写，经 [gpui-fast](https://github.com/longbridge/gpui-fast)（一个 fork）。没有 Electron，也没有 webview。octet 直接运行在本应用进程内，模型、扩展、技能和会话与终端里完全一致。支持 macOS、Linux 和 Windows（测试版）。

应用大小 16 MB，窗口约 0.4 秒出现，空闲时占用约 75 MB 内存。基于 Electron 的客户端需要 0.5 到 1.1 秒和 190 到 430 MB（[测试方法](BENCHMARKS.md)）。

[官网](https://pi-gpui.dev) · [下载](https://github.com/sternelee/pi-gpui/releases/latest) · [插件文档（英文）](PLUGINS.md) · [English](../README.md)

## 安装

macOS 13 或更高版本，Apple silicon：

从 [Releases](https://github.com/sternelee/pi-gpui/releases) 下载 `Pi-GPUI-*-aarch64.dmg`，把应用拖进「应用程序」。安装包经过 Apple 签名和公证。更新器下载同一位置的 `Pi-GPUI-*-aarch64.zip`，所以手动安装也可以用 zip。

Linux：

```sh
curl -fsSL https://pi-gpui.dev/install.sh | sh
```

脚本把应用装到 `~/.local/pi-gpui.app`，不需要 root。支持 X11 和 Wayland，需要 glibc 2.35 或更高版本（Ubuntu 22.04、Debian 12、Fedora 36）和 Vulkan 驱动。Linux 上快捷键用 `Ctrl` 代替 `⌘`，设置在 `~/.config/pi-gpui`。

Windows（x86_64，Windows 10 或更高版本，测试版）：

从 [Releases](https://github.com/sternelee/pi-gpui/releases) 下载 `pi-gpui-*-x86_64-windows.zip`，解压到任意有写权限的位置，运行 `pi-gpui.app\bin\pi-gpui.exe`。安装包还没有代码签名，SmartScreen 会提示一次：点「更多信息」→「仍要运行」。Windows 版随上游合并进来，尚未在本分支的 octet 版本上运行过；macOS 和 Linux 不受影响。

用链接打开项目，任何工具都可以：

```sh
open "pi-gpui://open?workspace=/项目/路径&session=/会话/文件.jsonl"
```

session 可省略；省略时以新会话打开该项目。

## 功能

- 界面语言支持英语、波兰语、俄语、乌克兰语和简体中文：设置 → 语言默认跟随系统，在语言文件夹里放一个文件即可新增语言或修改现有文案（[docs/LANGUAGES.md](LANGUAGES.md)）。
- 侧边栏显示项目和各自的会话。每个打开的会话都运行自己的智能体，切换会话不会中断工作。
- 斜杠命令：`/compact`、`/tree`、`/fork`、`/clone`、`/model`、`/thinking`、`/new`、`/name`、`/session`、`/copy`、`/export`。
- 类 Zed 的侧面板：左侧是项目；项目的文件（按 git 状态着色）与 git 改动在右侧浮动面板。右键面板标签可移到另一侧，拖动面板边缘可调整大小。
- 会话树与键盘导航：把会话移动到历史中的任意位置，可选为被离开的分支生成摘要。
- 跨项目搜索所有会话（`⌘⇧F`）：纯文本或正则，区分大小写与全字匹配。匹配行按会话分组，`↩` 或点击打开对应会话。搜索你的消息与智能体的回答，不含工具输出。
- 文件和图片可以粘贴或拖进输入框，以路径发送。消息和工具结果里的图片会直接显示。
- 工具审批：工作区写入与 shell 调用会先询问，具体效果直接显示在转录里。允许一次或拒绝。
- 工具调用指向其它会话（例如子代理）时，会显示一个按钮，可在侧边栏有该项目时打开它。
- 任意语言的插件：按钮、快捷键、状态栏，以及工具调用中的实时画面。见 [PLUGINS.md](PLUGINS.md)。
- octet 的扩展包，可在设置页安装。装了 `octet-pi-compat` 之后，pi 扩展会多出一个自己的输入框：填 `npm:pi-btw` 或一个路径，应用会执行 `pi install` 并显示它的输出。
- 每个会话可单独选择模型和思考级别，来自 octet 自己的模型目录，不改动终端的默认值。可直接在模型选择器里登录 provider。
- 模型旁的上下文环：上下文占用、提示缓存与 token 总量，全部来自智能体自己的用量记录。
- 压缩：`/compact` 或 ⌘⇧C 为较早的历史生成摘要，摘要显示在发生的位置。
- 会话可以重命名、隐藏、关闭（⌘W 停止它的智能体，会话保留）或删除（移到废纸篓，或 octet 自己的 `.trash`）。
- octet 注册表（`~/.octet/credentials/custom.json`）里声明的自定义 provider 会像内置的一样出现在模型选择器里。
- 应用从自己的 GitHub release 自更新：检查、下载、暂存，然后标题栏出现「重启以更新」，只有你点击时才执行。

## 快捷键

| 按键 | 操作 |
|---|---|
| `⌘N` | 新会话 |
| `⌘,` | 设置 |
| `⌘O` | 添加项目 |
| `⌘1` … `⌘9` | 切换到第 n 个打开的会话标签（按住 `⌘` 显示编号） |
| `⌘⇧R` | 重载所有打开的会话（全新智能体：加载更新后的扩展、技能与设置） |
| `⌘B` / `⌘R` | 显示或隐藏左 / 右面板 |
| `⌘⇧T` | 会话树 |
| `⌘⇧F` | 搜索会话（`⌥⌘C` 区分大小写，`⌥⌘W` 全字匹配，`⌥⌘X` 正则） |
| `⌘⇧C` | 压缩上下文（上下文环旁也有按钮） |
| `⌘⇧M` | 模型与思考级别 |
| `⌘⇧E` | 展开或收起步骤详情 |
| `↩` / `⇧↩` | 发送 / 换行（智能体运行时发送会转为追加指令） |
| `Esc` | 停止运行 |
| `/` | 命令菜单 |

会话树中：`↑↓` 移动，`←→` 在分支间跳转，`↩` 前往，`⌥↩` 前往并为被离开的分支生成摘要，`⌘↩` 从你的消息分叉。

Linux 上 `⌘` 为 `Ctrl`，`⌥` 为 `Alt`，唯一例外：压缩是 `Ctrl+Alt+C`，因为 `Ctrl+Shift+C` 在终端里是复制选区。

## 设置

`~/Library/Application Support/pi-gpui/settings.json`（Linux 为 `~/.config/pi-gpui/settings.json`）是唯一事实来源。应用在保存后立即应用，你或智能体都可以直接编辑；设置页（`⌘,`）写入同一文件并保留注释。

## 兼容性

智能体是 octet 0.10.x，链接进本二进制（tag 见 `Cargo.toml`）。

## Linux

- 设置、项目与插件在 `~/.config/pi-gpui`（或 `$XDG_CONFIG_HOME/pi-gpui`）。
- 每个用户只运行一个应用：再次运行 `pi-gpui`（带目录或 `pi-gpui://` 链接）会交给正在运行的应用。
- 未安装进 `pi-gpui.app` 目录的副本（发行版包、`cargo build`）不会自更新。

目前只在 arm64 虚拟机的 Ubuntu 24.04（GNOME/X11，以及 Weston 下的 Wayland）上测试过。其它桌面、真实 GPU 与 x86_64 构建尚未测试，故为 beta。

## 已知限制

- 终端里运行在同一个会话上的 octet 不会被检测到；octet 用租约保护会话文件，应用会遵守它。

## 开发

```sh
cargo test            # 单元测试加一次端到端 octet 会话
script/bundle.sh      # macOS：target/release/Pi GPUI.app
script/dmg.sh         # macOS：拖放安装的磁盘镜像
script/bundle-linux.sh  # Linux：target/release/pi-gpui.app 与发布压缩包
```

## 许可证

MIT
