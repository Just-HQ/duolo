# 新建任务时选模型（方案）

状态（2026-12-17）：第一阶段已实现，和方案不同的地方见末尾"实现时的调整"。基于 origin/main `3da3e7b8`。

## 为什么做

现在新建任务时不能选模型。代码里没有这个功能：`agent.toml` 没有声明模型的地方，`Task` 没有存模型的字段，
新建任务面板只有 Agent、终端/聊天、权限、账号。想换模型，只能在设置 → Agent 的"多带的参数"里写 `--model opus`，
这样所有任务都会用这个模型；或者等 Agent 启动以后，在它自己的界面里用 `/model` 换。

用户要的是：建任务时从下拉里选一个模型。拿得到模型列表的 Agent 显示列表，拿不到的让用户自己输入；
选的模型不能用时退回默认模型，不要让任务停在那里。

## 实测：各家怎么拿到模型列表（本机，2026-12-17）

一共有三个渠道。

**1. 聊天协议的握手**（Duolo 本来就要连这些协议）

- `claude` 协议：`initialize` 的回包里有 `models`，每一项有 `value`（可以传给 `--model`）、`displayName`、`description`、
  `supportedEffortLevels`。不会建会话。实测有 12 个以上（default、opus、sonnet、fable、haiku 和各个具体版本）。
- `codex` 协议：`model/list` 方法，每一项有 `id`、`displayName`、`description`、`isDefault`、`supportedReasoningEfforts`。
  不会建会话。
- `acp` 协议：只有 `session/new` 的回包里有。新版写在 `configOptions` 里 `category = "model"` 的那一项，
  有的 Agent 还会给不稳定版的 `models`（`availableModels`、`currentModelId`）。
  **`session/new` 会建一个会话**：实测 opencode、kilo、qwen、kimi 的历史里都会多出一个空会话。所以不能为了查列表去调它。

**2. Agent 自带的列模型命令**

- `opencode models`、`kilo models`：每行一个编号，可以直接传给 `-m`。
- `agy models`：每行是"编号<Tab>名字"，可以传给 `--model`。
- `gemini --list-models`、`grok models`、`pi --list-models`：输出是给人看的格式。本机这几个都没登录，
  看不到登录后的样子，所以第一版不接。

**3. 拿不到列表**：Copilot（ACP 只给了 mode 和权限两项）、Goose（ACP 只给了 provider），
以及本机没测出来的 CodeBuddy、Cline、dsh。这些只能让用户自己输入。

| Agent | 列表从哪来 | 列表里的编号能不能直接用在终端参数里 | 终端参数 |
|---|---|---|---|
| Claude | 握手 `initialize` | 能 | `--model` |
| Codex | `model/list` | 能 | `-m` |
| OpenCode / Kilo | `models` 命令；聊天时的 `configOptions` | 能 | `-m` |
| Antigravity | `agy models`；聊天时的 `models` | 能（`configOptions` 里的编号不行，见下面"聊天模式"） | `--model` |
| Kimi | 只有聊天时的 `configOptions` | 能 | `-m` |
| Qwen | 只有聊天时的列表 | **不能**：编号是 `$runtime\|openai\|deepseek-v4-flash(openai)` | `-m` |
| Hermes | 只有聊天时的列表 | **不能**：编号是 `anthropic:claude-…`，终端要用 `-m` 加 `--provider` | `-m` |
| Gemini / Grok / Pi | 有命令，第一版不接 | — | `-m` / `--model` |
| Copilot / Goose / CodeBuddy / Cline / dsh | 没有 | — | `--model`（dsh、Cline 待查） |

## 实测：模型名写错时会怎样

- **终端里，几乎都不会在启动时检查。** Claude、Codex、Kimi、Qwen、OpenCode 带着一个不存在的模型名都能正常启动，
  要等第一条消息发出去才报错。Claude 的 `-p` 甚至退出码还是 0。
- **聊天协议里设模型，大多会当场拒绝。**
  - Claude 的 `set_model` 返回 `error_code: "not_found"`，并且告诉我们现在实际用的是哪个模型。
  - ACP 的 `session/set_config_option` 和 `session/set_model`：kimi、opencode、qwen、agy 都返回 JSON-RPC 错误。
  - **Codex 是例外**：`thread/start` 带着不存在的模型名也照样成功，所以只能先拿 `model/list` 对照。

结论：**有列表的 Agent，启动前就能对照列表发现写错了**；聊天模式下，Agent 拒绝了也能马上发现。
这两种情况都退回默认模型，并告诉用户。
**终端模式又没有列表**的（Copilot、Goose 等），Duolo 没法在启动前知道模型名对不对。
按 docs/agent-compat.md 的原则，Duolo 不靠认画面上的字判断状态，所以这种情况由 Agent 自己在终端里报错，
用户在任务顶部改一下模型就行（第二阶段）。

## 一、声明（`agent.toml`）

```toml
[models]                   # 能选模型。没有这一段就不能在终端里选（聊天模式见下面）
args = ["--model", "{model}"]  # 终端里启动时加的参数，{model} 换成模型编号。每次启动都带，包括接回会话
flags = ["-m"]             # 上面没写、也是选模型的参数（别名）：用户自己多带的参数里已经有了，Duolo 就不加
list = ["models"]          # 列模型的命令，可以不写
format = "lines"           # list 输出的格式。lines：每行一个编号；tsv：编号<Tab>名字
chat_ids = false           # 聊天协议给的编号不能用在 args 里（Qwen、Hermes）。这样那份列表只在聊天模式下用；默认 true
```

- 内置的插件都补上这一段。Copilot、Goose 这种只写 `args`，表示可以选，但没有列表。
- 设置里加的 ACP Agent（`added_in_settings`）不用声明：聊天模式下自动用 `configOptions` 里的列表。
- 内核只认识 `lines`、`tsv` 这两种通用格式，不写任何产品名。
  以后要接 Gemini、Grok、Pi 的格式，加到 `crates/duolo-agent/src/models/`，和 `transcript/` 的写法一样。

## 二、数据

- `Task` 加一个字段，结构和 `account` 一样，带着 Agent 种类（模型是跟着 Agent 种类走的）：

  ```rust
  /// The model its writer uses, chosen for this task: for agents of `agent` only. None: the agent's own default.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub model: Option<TaskModel>,

  pub struct TaskModel { pub agent: AgentKind, pub id: String }
  ```

- 换写代码的 Agent 时，如果换成了别的种类，就不再用这个模型；分出的任务是同一种 Agent 时，继承这个模型。
- 审阅者不受影响，还是用它自己的默认模型和 `[review]` 里写的参数。
- 模型列表的缓存放在 `~/.duolo/models.json`，按"Agent 种类 + 账号"分开存
  （订阅和 API key 能用的模型不一样）。每一项记下：模型列表（编号、名字、说明、是不是默认）、什么时候查的、
  查的时候 Agent 是哪个版本、从哪来的（命令、协议握手、聊天会话）、编号能不能用在终端参数里。
- 存的是用户选的那个编号原样，不换成它实际对应的模型：选了 Claude 的 `opus`，以后出了新的 Opus 自动用新的。
  这些不是任务的状态，所以不放进 `state.json`，也不经过 `Engine::update`。

## 三、什么时候查列表（性能）

按 docs/performance.md 的要求，不轮询，只在列表可能变化的时候查：

1. **开聊天会话时顺手记下**：Claude 的 `initialize`、ACP 的 `session/new` 本来就会返回列表，没有额外开销；
   Codex 多发一次 `model/list`。这是 Kimi、Qwen、Hermes 唯一的来源，所以它们要先开过一次聊天模式的任务才有列表。
2. **在新建任务面板里选中某个 Agent 和账号，并且缓存已经过时的时候**，在后台查一次（过时的标准见下面"列表会变"；`duolo_engine::ops`，
   不拿着引擎的锁）：
   - 声明了 `list` 命令的：带着这个账号的环境变量，在一个空的临时目录里运行，10 秒超时；
   - 协议是 `claude` / `codex` 的：起聊天进程，握手（`initialize` 或 `model/list`）后结束整棵进程树。不建会话，大约 2 秒；
   - 只有 ACP 列表的：不查，等第 1 条。
   同一个"Agent + 账号"同时只查一次；查失败了，1 小时内不再查。
3. 面板先显示缓存，后台查到了再刷新。没有缓存时只显示"默认"和输入框，不让用户等。

### 列表会变

模型列表会在三种情况下变化：

| 原因 | 例子 | 怎么发现 |
|---|---|---|
| Agent 升级了 | Claude Code 的模型表是写在它的版本里的（带一个它不认识的模型名时，它会提示"更新 Claude Code"） | 缓存里记着查的时候的版本，和现在的版本（`Plugin::version`，已经有缓存，不另外起进程）不一样就算过时。Duolo 一键升级 Agent 以后直接清掉这个 Agent 的缓存 |
| 服务端变了，Agent 没升级 | Codex 的 `model/list`、opencode 的 models.dev 是从网上拿的；新模型上线，旧模型下线 | 超过 24 小时算过时；每次开聊天会话都会顺手更新（不花额外的代价）；菜单里有「刷新」按钮，点了马上重新查 |
| 账号变了 | 重新登录、换了套餐、换了 API key | 缓存本来就按账号分开存；某个账号重新登录或者被删以后，清掉它的缓存 |

对用户的影响：

- **选「默认」的任务不受影响**：用的就是 Agent 自己的默认模型，Agent 换了默认模型，任务就自动跟着换，Duolo 不用管。
- **新模型还没进缓存时**：用户可以在输入框里直接输入它的编号。这时**不能因为编号不在旧列表里就退回默认**：
  启动前如果发现模型不在缓存列表里，先重新查一次（在引擎的锁外面，claude、codex 和列模型命令都只要大约 2 秒）；
  还是不在才退回默认。查不了（例如只有 ACP 列表的 Agent），就照用户输入的传给 Agent，由它自己判断。
  只有聊天模式下 Agent 明确拒绝了，才一定退回默认。
- **选过的模型被下线了**：以前的任务过几周再接着做时，启动前对照列表发现不在了，就退回默认模型并提示，不会卡住。

## 四、启动时怎么用

写代码的 Agent 每次启动时，模型按这个顺序定：任务选的 → 设置里给这种 Agent 设的默认模型（第二阶段） → 不指定。

**终端模式**：

- 有缓存列表，而且列表的编号能用在终端参数里：模型不在列表里时先重新查一次（见上面"列表会变"），
  还是不在就不传参数（用默认模型），并记一条事件。
- 没有列表：照用户输入的传进去，对不对由 Agent 自己报告（见上面"模型名写错时会怎样"）。
- 用户在设置里多带的参数已经有了 `args` 或 `flags` 里的参数时，Duolo 不加。和权限参数的处理一样，用户自己写的优先。
- 额度用完换账号重新启动时，按新账号的列表再对照一次。

**聊天模式**（启动时不传参数，握手以后用协议设模型，这样被拒绝了能马上知道，还在默认模型上）：

- `claude`：`initialize` 以后发 `set_model`；回包是 `error` 时，事件里写上它说的实际在用的模型。
- `codex`：先 `model/list`，在列表里才在 `thread/start` / `thread/resume` 里带上 `model`；不在列表里就记事件。
- `acp`：模型编号在 `configOptions` 那一项的选项里 → `session/set_config_option`；在 `models.availableModels` 里 →
  `session/set_model`（Antigravity 的 `agy models` 编号只在这里）；两边都没有或者被拒绝 → 记事件。
  接回会话（`session/load`、`session/resume`）以后也一样再设一次。

**退回默认时的提示**：任务里记一条 `EventKind::ModelUnavailable { agent, model }`。
桌面对话里显示一行"{model} 不可用，已用默认模型"；终端模式在顶部的提示条里显示同一句。
手机上旧版本不认识这个事件，原样存下、不显示（现有规则）。

## 五、界面

- **桌面新建任务**（`NewTaskPanel.tsx`）：在 `PermissionMenu`、账号菜单旁边加 `ModelMenu`。这种 Agent 能选模型时才显示
  （终端模式下要有 `[models]`；聊天模式下协议能设模型）。
  - 按钮上显示模型的名字。没选的时候是一个芯片图标，悬停提示是翻译过的"这个任务用哪个模型"。
  - 菜单第一项是「默认」，副标题是列表里标了默认的那个模型（例如"Opus 5.5"），不知道就不写。
  - 下面是列表：名字和说明；超过 12 项时顶部有搜索框（Kilo 有 417 个）。
  - 底部有一个输入框：「使用其他模型…」，回车就用输入的编号。没有列表时只显示「默认」和这个输入框。
  - 列表正在查的时候，显示一个小的转圈，不挡操作。列表旁边有一个「刷新」图标按钮（带翻译过的悬停提示），点了马上重新查。
  - 不记住上次选的（和账号一样），每次默认「默认」。想一直用某个模型，到设置里给这种 Agent 设默认模型（第二阶段）。
  - 切换终端/聊天模式后列表可能不一样（Qwen、Hermes 只有聊天模式有列表）：选中的模型不在新列表里、也不是手动输入的，就回到「默认」。
- **命令行**：`duolo new --model <编号>`，`--help` 的文案放在 `cli.help.model`。
- **远程主机上的项目**：第一版只能手动输入（列表要在那台主机上用它的账号查，留到以后）。

## 文案（先加 `locales/en.json`，再补齐其他 13 种）

`model.default`、`model.defaultIs`（"默认 · {model}"）、`model.pickForTask`、`model.other`、`model.otherPlaceholder`、
`model.search`、`model.loading`、`model.refresh`、`model.unavailable`（"{model} 不可用，已用默认模型"）、`cli.help.model`。

## 测试

- `duolo-agent`：解析 `[models]`（写了不认识的字段报错）、`lines` / `tsv` 两种格式、`launch` 加参数（用户自己带了 `-m` 时不加，
  接回会话时也带）。
- `duolo-chat`：用 `testing.rs` 的录制回放，覆盖三种协议拿列表、设模型、被拒绝后退回默认；Codex 不在列表里时不带 `model`。
- 引擎：`Task.model` 换 Agent 种类时不再用、分出任务时继承；终端模式下对照列表；退回默认时记事件。
- 缓存：Agent 版本变了、超过 24 小时算过时；升级、重新登录后清掉；不在旧列表里的模型先重新查、查到了就照用，不退回默认。
- 桌面：`NewTaskPanel.browser.test.tsx` 覆盖：没有 `[models]` 时不显示；有缓存时显示列表；手动输入；选了以后传给 `createTask`；
  切换终端/聊天时选中的模型回到默认。
- 真机：Claude、Codex、OpenCode、Kimi 各建一个终端模式和一个聊天模式的任务，确认实际用的是选的模型（看它的状态栏或者会话记录里的 `model`）；
  各输一个错的模型名，确认退回默认并有提示。

## 分阶段

| 阶段 | 内容 |
|---|---|
| **1** | 声明、`Task.model`、缓存和三种查列表的方式、终端和聊天模式按选的模型启动、退回默认和提示、桌面新建任务的模型菜单、`duolo new --model`、内置插件都补上 `[models]`、docs/agents.md |
| **2** | 已有任务改模型（聊天模式马上生效，终端模式要重启，和改权限一样）、设置 → Agent 里每种 Agent 的默认模型、定时任务、手机新建任务（契约加 `CreateTask.model` 和 `features.task_model`）、推理强度、Gemini/Grok/Pi 的列表格式、远程主机 |

## 需要拍板的决策

| # | 问题 | 建议 |
|---|---|---|
| M1 | 选的模型不可用怎么办 | 退回默认模型，并在任务里提示（已定） |
| M2 | 终端模式又没有列表时，写错了怎么办 | Duolo 发现不了，由 Agent 自己报错；用户改模型后重启（第二阶段可以在任务顶部改） |
| M3 | Kimi、Qwen、Hermes 这种只有 ACP 列表的，要不要专门建一个会话去查 | 不建（会在它们的历史里留下空会话），等第一次开聊天模式的任务时记下 |
| M4 | 新建任务时要不要记住上次选的模型 | 不记住，每次默认「默认」；常用的模型在设置里给这种 Agent 设成默认（第二阶段） |
| M5 | 推理强度（Claude 的 effort、Codex 的 reasoning effort、ACP 的 thought_level）要不要一起做 | 第一版不做，列表里已经有这些信息，第二阶段加 |
| M6 | 列表多久算过时 | Agent 版本变了，或者超过 24 小时；开聊天会话时顺手更新，菜单里可以手动刷新 |

## 实现时的调整

- **终端启动时不在锁里重新查列表**：启动在引擎的锁里进行，不能等几秒。改成两步：建任务时（`ops::create_task`，锁外面）
  选的模型不在缓存的列表里就先重新查一次；启动时只看缓存，列表新鲜而且没有这个模型才退回默认，列表过时了照样传过去，
  并在后台重新查，下次启动就对了。
- **Codex 只在选了模型时才发 `model/list`**：不选模型时不为了顺手更新列表让每个聊天会话多等一次请求；列表靠新建任务面板在后台查。
- **菜单里搜索和输入合成一个输入框**：输入的文字过滤列表，没有完全一样的编号时第一行是"使用 {model}"，回车就用它。
  列表最多显示 200 项，其余的靠搜索。
- **升级 Agent、重新登录后不专门清缓存**：缓存记着查的时候 Agent 的版本，版本变了自动算过时；重新登录换了套餐的，
  24 小时后或者点「刷新」更新。删掉账号时清掉它的缓存。
- **提示条可以关掉**：`model_unavailable` 事件在任务顶部显示一条可关掉的提示（按任务和事件编号记住关过的），换了写代码的 Agent 后不再显示。
- **声明了 `[models]` 的内置插件**：Claude、Codex、OpenCode、Kilo、Kimi、Antigravity、Qwen（`chat_ids = false`）、
  Hermes（`chat_ids = false`）、Gemini、Grok、Copilot、Goose、CodeBuddy、Pi。有列模型命令的是 OpenCode、Kilo（`lines`）
  和 Antigravity（`tsv`）。其余内置插件没有核实过参数，没有声明：终端里不显示模型菜单，聊天模式下照样能选。
- **建任务时重新查列表有节制**：列表 10 分钟内刚查过、或者 1 小时内查失败过，就不再查，免得每次用一个列表里没有的模型建任务都要等几秒。
- **只有聊天会话才拿得到的列表（Kimi、Qwen、Hermes）不在终端里挡模型**：这种列表没法重新查，新出的模型可能不在里面，所以照传给 Agent，由它自己判断。
- **用户在设置里给这种 Agent 加的参数已经指定了模型**：用用户的，Duolo 不再传模型，也不提示"不可用"。
- **拿不到列表时照传**：Codex 的 `model/list` 失败（旧版本没有这个方法）就把模型照传过去；ACP 接着旧会话时，回包里没有模型信息的不设模型、也不提示（会话可能还在建的时候设的模型上）。
- **缓存文件按"读最新的、改一项、写回去"保存**：桌面应用和命令行各自保存时不会互相覆盖；聊天会话每次打开拿到同样的列表，10 分钟内不重复写文件。


## 后续调整

- Grok 和 Cursor CLI 通过 `acp_list` 在会话前查询，Kiro 用 JSON 列表，Pi 用无会话 RPC。模型声明和当前行为见 [Agent 文档](../agents.md)。
- 只有支持严格校验的完整列表能排除模型。第三方供应商和可能不完整的列表允许自定义编号，ACP 交给 Agent 验证。
- 本机模型偏好在任务创建成功后按 Agent 和实际账号保存。选择默认会清除偏好，自动选账号仍保持自动。
- 新建任务面板收起时保留组件，释放焦点、语音和拖图监听。草稿图片只留在当前窗口，跨重启沿用文字和 Issue 的存储。
