# 设置里添加的 Agent：手机图标和远程主机

**状态**：已决定（2026-12-16），都按建议做：图标按需请求、按哈希缓存；iOS 加 path 解析器；按主机分开添加；
远程项目的 Agent 列表换成主机的，这次一起做。

任务 #266 让「设置 → Agent」能添加任何命令行 Agent 和任何 ACP Agent（`duolo_agent::custom`，写成
`~/.duolo/agents/<id>/agent.toml`）。内置 Agent 在桌面、手机、远程主机上都一样；设置里添加的 Agent 有两处缺口：

1. **手机上没有它的图标**。内置 Agent 的图标由 `mobile/scripts/gen-agent-icons.mjs` 在构建时转成 iOS imageset 和
   Android VectorDrawable；用户添加的 Agent 不在里面，手机上只显示首字母。
2. **远程主机（WSL、SSH）用不到它**。添加、移除、ACP Registry 只是桌面本机的命令（`agent_plugins`、`add_agent`、
   `remove_agent`、`acp_registry`、`add_acp_agent`），不是主机命令；主机读的是它自己的 `~/.duolo/agents`。
   在远程项目里新建任务时，界面列出的却是本机的 Agent，选了本机才有的会在主机上报 `unknownAgent`。

## 1. 手机图标

**做法**：电脑把图标随 Agent 列表发给手机，手机按图标的哈希缓存，没有的才要。

- 协议（先改 `mobile/contract/wire.json`、`behavior.json`）：
  - overview 的 `agents[]` 每项可多一个 `icon`：图标内容的短哈希（16 位十六进制）。只有手机可能没有的才带，也就是
    设置里添加的（`Plugin::is_custom`）；内置的照旧用打包进应用的。
  - 新请求 `agent_icon {kind}`，回 `{kind, icon, viewBox, paths}`：`paths` 是一组 SVG path 数据字符串，已经把
    `line`、`circle`、`ellipse`、`rotate()` 换成 path，和生成脚本认的是同一套。认不了的图标不带 `icon`，手机显示首字母。
- 转换放在 Rust（`duolo-agent` 里一个小模块，纯计算，不联网），生成脚本改为调用同一套规则，两边不会画得不一样。
- 手机：Android 用系统自带的 `PathParser` 画；iOS 没有现成的 path 字符串解析，要加一个小解析器（只认 M/L/H/V/C/S/Q/T/A/Z，
  核心库里写，带单元测试）。颜色仍用 `icon_color`。缓存按哈希存在手机的数据库里，换了图标哈希就变。
- 代价：一次请求大约 1–3 KB，只在第一次看到某个哈希时发；overview 每个这样的 Agent 多 20 字节。

**要定的**：
- 同意"按需请求 + 哈希缓存"，而不是把图标整个放进 overview（后者每次 overview 都带，见 [overview-size.md](overview-size.md)）。
- iOS 加 path 解析器，还是改由电脑把图标画成 PNG（要给桌面加 `resvg` 依赖，手机不用解析，但放大会糊）。建议前者。

## 2. 远程主机

**做法**：这五条命令改成主机命令（`duolo-host/src/commands.rs` 的 `host_commands!`），设置页按主机分开。

- 「设置 → Agent」下面多一个"添加到"（只有连着主机时才出现，默认本机），添加、ACP Registry 对选中的主机做，
  选中主机时列出在那里添加的 Agent，可以移除。上面的权限、参数、环境变量是这台电脑的设置，不跟着换。
  下载 ACP 的版本时下载的是主机那个系统的（Registry 按系统给），装在主机的 `~/.duolo/acp/`。
- 新建任务、换 Agent 时，远程项目的 Agent 列表用那台主机的 `agent_plugins(host)`，不再用本机的。
- 一键安装、登录只在本机做：主机上没装的 Agent 只给出安装命令。
- 不另做"主机太旧"的提示：WSL 主机装的总是桌面这一版的 Duolo；自己配的主机版本旧时，调用会报错。

**要定的**：
- 按主机分开添加（上面的做法），还是"添加一次，所有连着的主机都加上"。后者省事，但命令在主机上不一定存在、
  路径也可能不同（Windows 上的 `C:\…` 在 WSL 里不能用），容易加出用不了的 Agent。建议前者。
- 远程项目的 Agent 列表换成主机的，会顺带修掉"选了主机上没有的 Agent"这个现有问题；这算这次一起做，还是单独一个任务。

## 不在这次范围

- 内置 Agent 的图标仍由生成脚本打包进手机应用，不改。
- `duolo-engine/src/acp_registry.rs` 留在引擎里：和 `updates.rs` 一样是"联网查 Agent"的事，放进 `duolo-agent`
  会让只读声明的 crate 带上联网和解压的依赖。
