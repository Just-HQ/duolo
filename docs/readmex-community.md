# 在 Duolo 里接入 ReadmeX 社区

状态：**第一版已做完**（2026-12-15），实际做成的样子见文末。设计稿：[docs/design/community/](design/community/README.md)。

## 目标

用户用 Duolo 干活时，随时能在社区里交流：

- 不离开当前任务：聊天在主窗口右侧，和任务并排，终端照常能用；侧边栏底部一个按钮打开、再按一下收起。
- 和 Duolo 是一个东西：Duolo 的样式、主题、14 种语言，不像嵌了一个网页。
- 和 ReadmeX 网站、ReadmeX 手机 App 是同一个群、同一个账号。

不做：Duolo 自己的账号体系（身份就是 ReadmeX 账号）；在 Duolo 里做社区管理、发帖这些 ReadmeX 的其他功能。

## 方案：Duolo 做 ReadmeX 的一个原生客户端

Duolo 自己画聊天界面，调 ReadmeX 给原生 App 开放的接口（ReadmeX 仓库的
`mobile-app/native/shared/api-contract.md`）。比较过的另两种接法（iframe 嵌入、WebView 打开网页）样式、语言、登录都做不好，
不用。

ReadmeX 已全站开放（`access.required=false`，不要邀请码），匿名能读，登录后能发言。

## 已定的

| 问题 | 决定 |
|---|---|
| 方案 | 原生客户端，按下面的分步做 |
| 官方社区 | 先不定：社区的 slug 是设置项，默认 `duolo`，在聊天面板的设置里改；找不到这个社区时面板说清楚并让用户改 |
| 准入 | ReadmeX 已全部开放，不需要 |
| 第一版范围 | 官方社区群，加"AI 头条"：ReadmeX 当天的热门头条，点开在浏览器里看。项目社区、私信先不做 |
| 登录 | 单独登录 ReadmeX：浏览器里用 GitHub / Google，或邮箱 + 验证码（不用密码）。两种都要 ReadmeX 配合改（2026-12-16，见"登录和安全"） |

## 第一版（P0）

### 用户看到的

- 侧边栏底部一个"社区"按钮，点开主窗口右侧的面板，再点收起。面板宽度可拖，记住开关和宽度。
- 面板顶部两个标签：**聊天**、**AI Trending**（ReadmeX 的 AI 头条，各语言都用这个英文名）；右上角有"在 ReadmeX 打开"、设置（社区 slug、退出登录）、收起。
- **AI 头条**：ReadmeX 热门列表的前 20 条（标题、来源；取自 `GET /api/news?sort=popular` 的第一页，和 ReadmeX 首页头条同一个顺序，
  手机 App 的"热门"也用它），前三条的序号是深浅不同的红色。点一条在浏览器里打开 `https://readmex.ai/story/<slug>`。不登录也能看。
- **聊天**：
  - 不登录也能看社区群的消息；要发言时显示登录卡片：标题"Duolo 社区由 ReadmeX 提供"，GitHub、Google 两个按钮，
    下面是邮箱（自动填上次用的）+ 发送验证码，发出后出现 6 位验证码框，输满 6 位自动登录。文字尽量少。
  - 登录了但没加入社区：输入框换成"加入社区"按钮（ReadmeX 只许社区成员在群里发言）。
  - 消息：作者、时间、文字（网址可点，在浏览器里打开）、回复引用、图片附件；自己的消息可以删除。
  - 发消息：Enter 发送、Shift+Enter 换行；点一条消息的"回复"引用它；写 `@Readmex` 问 AI（ReadmeX 回答）。
  - 往上滚到顶自动加载更早的消息；新消息实时到；发送失败可以重试，不会重复（每条带固定的 `clientId`）。
  - 草稿在面板关掉再开时还在（Duolo 不重启的话）。
- 社区不存在（slug 写错或还没建）、断网、ReadmeX 报错：面板里一行说明和"重试"，不弹窗。

### 实时和代价

照 ReadmeX 手机端的做法：**面板开着、窗口在前台时**每 3 秒拉一次新消息（`?after=<seq>`，只返回变化），失败后 8 秒一次直到成功；
连续 20 次没有新消息放慢到 10 秒，有新消息或用户发了消息回到 3 秒。面板收起、窗口看不见时完全不拉。每次是一个很小的 HTTPS
请求，不起进程。头条打开标签时拉一次，之后 10 分钟内不重拉。

### 登录和安全

- 两种登录，ReadmeX 都在 `Set-Cookie` 里给登录 Cookie（90 天、用着就续期）。插件把 Cookie 存进系统钥匙串（`secrets:own`），
  只在发往 `https://readmex.ai` 的请求里带上，不写日志、不给界面。
- 邮箱验证码：ReadmeX 给原生 App 的邮箱网关 `POST /api/auth/native/email` 加了 `sendSignInCode {email}` 和
  `signInWithCode {email, otp}`（不要密码、不要人机验证，网页上仍然不开放）。只给已有账号的邮箱发码；没有账号的邮箱回答
  一样、不发信、不建账号。插件把发过码的邮箱存在插件存储里（`email`），`status` 带回给界面下次自动填上。
- 浏览器登录（RFC 8252 回环）：插件在 `127.0.0.1` 上随机开一个端口，生成 PKCE verifier / challenge 和 state，界面在
  浏览器里打开 `https://readmex.ai/native-auth?challenge&state&platform=duolo&port&provider&lang`。浏览器没登录 ReadmeX 就
  直接跳 GitHub / Google（GitHub 已登录、授权过的话一下就回来），然后点"以 XX 的身份继续登录 Duolo"；ReadmeX 只肯跳回
  `http://127.0.0.1:<同一端口>/callback?code&state`。插件核对 state，用 `POST /api/auth/native/exchange {code, verifier}`
  换 Cookie，浏览器里显示"已登录，可以回到 Duolo 了"。code 60 秒内一次有效，没有 verifier 换不出来。
  - 端口最多等 10 分钟；每 250ms 看一次端口有没有请求（只在用户点了按钮后），取消、再点一次、用验证码登上、退出都会结束等待。
  - 界面每秒问一次插件 `browserState`（插件内存里的状态，不联网），面板关掉就不问了；重新打开时还在等就接着等。
  - ReadmeX 那边：`platform=duolo` 必须带 1024–65535 的端口，手机平台不许带端口；Duolo 不能管理登录方式（`purpose=methods`）；
    迁移 121 让交接记录允许 `duolo` 平台。
- 所有写操作带 `Origin: https://readmex.ai`（ReadmeX 的同源检查）。
- 退出登录：调 ReadmeX 的退出，删掉钥匙串里的 Cookie 和面板里的缓存。只退 Duolo 这一处。
- Cookie 失效（401）：清掉登录状态，面板回到"看消息 + 登录才能发言"。
- 附件图片要带登录状态下载（ReadmeX 没有公开的附件地址）：插件下载后分块（每块 480 KiB，插件的一次回答最多 1 MiB）交给界面，
  界面拼成 `data:` 地址；只下载图片，限 10 MiB。插件只留最后一张，界面一张一张地取。
- 并发：会话开始或结束（登录、退出、ReadmeX 判定失效）都换一"代"；换代之前发出的请求，回来时既不刷新也不清掉新的会话。
  插件留的那张图片也记着是哪一代的，换代后不再给出。
- 登录（验证码、浏览器）开始时就换一代；ReadmeX 给了登录 Cookie 后，先用它查出是谁，再看这一代是否还在（之后没有别的登录、
  退出）、浏览器登录是否还没被取消，都满足才存进钥匙串，浏览器登录同时标成完成。先发出的登录迟到不会顶掉后来的，
  取消要么赶在保存前、要么看到已完成，不会出现取消了却登上。
- 浏览器登录一开始就登记，钥匙串这类慢操作之后再查一次有没有被取消；界面拿到地址后先核对是不是自己最新的那次，不是就
  不打开浏览器、按编号取消插件那次。取消时插件若说已经完成，界面重新读账号，显示已登录。
- 加入社区带上面板显示的社区名，回来的群和面板的社区对不上时重新查状态（换社区已保存、但状态还没回来时）。
- 重发验证码时，上次成功发出的验证码框保留；重发失败只显示原因。
- 一页消息超过 768 KiB 时截短（ReadmeX 一页新消息最多 100 条、每条最多 12000 字）：新消息留最早的，游标按 ReadmeX 的规则
  算到留下的最后一条，`hasMore` 让界面接着取；最新一页或历史留最新的，更早的算作历史再加载。

### 语言

- Duolo 的界面文字走 `locales/*.json`，14 种语言。
- 请求 ReadmeX 时 `lang` 用 Duolo 的语言里最接近的：中文（简繁）用 `zh`，其他用 `en`；头条、ReadmeX 报错的句子按这个语言返回。
- ReadmeX 的报错：已知的几种（验证码不对、验证码失效、邮箱格式不对、请求太频繁、要先加入社区、社区不存在）在 Duolo 这边按 `code`
  翻译；其他的显示通用报错，后面附上 ReadmeX 自己的那句话（中文或英文）。
- 用户发的消息原样显示。

## Duolo 这边怎么做

社区是内置插件 `duolo.community`，按"内核不认识内置插件"的规则：

- Rust（`plugins/duolo.community/`）：只依赖 `duolo-plugin-api`、`duolo-core`，用工作区已有的 `ureq` 发 HTTPS 请求。
  负责 ReadmeX 的接口、登录、Cookie 存钥匙串、社区 slug 存插件存储、把 ReadmeX 的报错换成 Duolo 的报错。
  能力：`net:readmex.ai`、`secrets:own`、`url:open`。命令都作为 job 跑（要联网），每个请求 15 秒超时。
- 界面（`app/src/plugins/community/`）：只用插件上下文（`ctx.command`、`ctx.call("url/open")`）和公共 UI 模块。

| 命令 | 做什么 |
|---|---|
| `status` | 登录的用户（没登录为 null）、社区 slug、ReadmeX 的语言 |
| `sendCode` / `signInWithCode` | 发登录验证码（并记住邮箱）；用验证码登录 |
| `providers` | ReadmeX 开了哪些浏览器登录（读 `/api/auth/native/config`），界面只显示开了的按钮 |
| `browserSignIn` / `browserState` / `cancelSignIn` | 开始浏览器登录（返回要打开的地址和这次登录的编号）；等到哪一步了；取消（可只取消某个编号；返回取消前的状态，`done` 说明已经登上） |
| `signOut` | 退出 |
| `setCommunity` | 改社区 slug（只许 ReadmeX 的 slug 字符） |
| `room` | 打开社区群：房间、社区名字、是否已加入 |
| `join` | 加入社区 |
| `messages` | 最新一页、`after`（新消息和删除）、`before`（更早的历史） |
| `send` / `delete` / `read` | 发消息（`clientId`、`replyTo`）、删自己的消息、标记已读到显示过的位置 |
| `attachment` | 下载一张图片附件，给 `data:` 地址 |
| `headlines` | AI 头条前 20 条 |

### 内核加的通用扩展点

只加一个：**右侧停靠面板**，入口位置 `app.dock`。

```toml
[[contributes.entries]]
id = "community"
slot = "app.dock"            # 侧边栏底部的按钮；点了在主窗口右侧打开这个窗口，再点收起
icon = "message-square"
title = "%community.title%"
action = "panel:community"
```

- 和 `sidebar.footer` 一样只开内置插件的原生窗口（`panel:<native>`），要图标；窗口拿到的是整个应用的上下文（没有项目）。
- 界面：侧边栏底部的按钮是开关，开着时高亮；主窗口右侧一个可拖宽度的栏，同时只开一个。开关和宽度存在本机（`localStorage`）。
  窗口的 `onDone` 收起面板。插件停用时按钮和面板一起消失。
- 原来草案里的"插件向界面推送事件""插件后台长连接""系统浏览器登录助手""侧边栏角标"第一版都用不上（轮询、邮箱登录），
  等做到需要它们的功能时再加。

## 分步

| 步 | 内容 | 仓库 |
|---|---|---|
| 1 | 本文档定稿 | Duolo |
| 2 | 内核：`app.dock` 位置和右侧面板 | Duolo |
| 3 | `duolo.community` P0：邮箱登录、社区群（历史、实时、发送、回复、@Readmex、图片、删除）、AI 头条、社区 slug 设置、14 种语言 | Duolo |
| 4（P1） | 未读角标（插件后台轮询或 `/api/stream`）、Agent 叫你时面板自动收起、快捷键、Markdown 和代码块、粘贴图片发送、@某人补全 | Duolo |
| 5 | GitHub / Google 登录、邮箱验证码登录（去掉密码登录）：ReadmeX 的 `/native-auth` 支持 `platform=duolo` 和本机回环回调；原生邮箱网关加验证码登录 | 两边（已做） |
| 6（P2） | 项目社区（按项目的 GitHub 地址找）、私信、@我的系统通知、14 种语言的 `lang`、Duolo 手机端进社区 | 两边 |

## 风险

- 聊天界面在 Duolo 里重新做一遍，ReadmeX 以后加的聊天功能 Duolo 要跟进；不认识的消息（贴纸、卡片）显示"在 ReadmeX 里查看"。
- ReadmeX 的接口是几个客户端共用的协议，Duolo 只用约定里写了的接口和字段。
- 公开群的内容审核、举报由 ReadmeX 负责，Duolo 不另做。

## 第一版实际做成的样子

- **内核**：入口位置 `app.dock`（`duolo_plugin_api::manifest::slot::APP_DOCK`），清单检查和 `sidebar.footer` 一样（只开原生窗口、
  要图标）。界面：`app/src/lib/dock.ts`（开着哪个、宽度，存 `localStorage`）、`app/src/components/Dock.tsx`（主窗口右侧的栏，
  拖左边缘调宽，双击恢复默认宽度）、侧边栏底部的开关按钮。宿主不用改：`Host::entries()` 本来就按位置原样给界面。
- **插件**：`plugins/duolo.community/`（`readmex.rs` 是 ReadmeX 的接口和 Cookie，`lib.rs` 是命令）和
  `app/src/plugins/community/`。能力 `net:readmex.ai`、`secrets:own`、`storage:own`、`url:open`。
- **和设计不同的地方**：
  - 社区不存在时，ReadmeX 的社区详情接口返回的是通用的 `error.notFound`（不是 `error.communityNotFound`），插件把这个接口的
    404 一律当成"没有这个社区"。
  - 消息里的 Markdown 先按纯文本显示（网址可点）：Duolo 的 Markdown 组件不在插件能用的公共 UI 里，放进去要先想清楚里面的
    链接和本地文件怎么走插件上下文，留到 P1。
  - 删除自己的消息是"点两下"确认，不弹窗。
  - 已读：列表在最底下、窗口在前台时才标记到最后一条；往上翻着看时来的新消息，翻回底部才算读过。
  - 草稿和发出去还没回来（或失败）的消息按"账号 + 社区"留在内存里，关面板、切到头条再回来都还在。账号按 ReadmeX 的用户
    id 区分（用户名在改名、删号后会被别人用）。主动退出登录时清掉这个账号的；会话被 ReadmeX 判定失效时留着，同一个账号
    重新登录后还能重试，别的账号看不到。下载过的图片换账号就清掉。
  - 发出去的消息 ReadmeX 收到后记下位置；列表里已经有它（按 `clientId`），或它已在列表最新一条之前（在历史里），就不再
    显示成"发送中"。不管是消息先到还是回执先到；发出后、被看到前就被删掉的，按新消息页里的删除记录清掉。
  - 公开群对 ReadmeX 判定失效的会话照样回答，只是当游客（`canPost: false`），不报 401：已登录的人从能发言变成不能发言时，
    重新查一次登录状态。
  - 登录请求发出后不能取消（ReadmeX 那边已经在登录了），等它回来；这个状态由面板保管，切到头条再回来也还在。
  - 面板关掉后才回来的账号状态不再生效；同时有几个状态请求时只用最后发出的那个。登录、退出、换社区的结果回来得太晚
    （面板已经关了重开，或者之后又发了别的请求）而没用上，或者失败了（可能已经做了一半：换社区先保存再查账号）时，正在
    显示的面板重新查一次登录状态。失败的状态查询和成功的一样按顺序取舍，迟到的旧失败不会盖掉新结果。
  - 状态里有人登录了，登录表单就关掉，不管是哪个面板的表单登的。聊天区打开的群和面板知道的社区对不上时，不显示这个群，
    先重新查状态，草稿不会发到别的群。
  - 登录拿到 Cookie 后查不到是谁（比如超时）时，插件丢掉这次的会话（只丢这一代的），登录算失败，不会出现插件在用一个
    账号、界面却显示没登录。
  - 窗口很窄时侧边栏（最窄 220px）和停靠栏（最窄 240px）一起让出位置，任务区至少留 240px；侧边栏记住的宽度不变。
- **测试**：`cargo test -p duolo-community`（Cookie、报错、命令；`-- --ignored` 连 readmex.ai 以游客身份走一遍读群、头条、
  社区不存在、错误的验证码）、`app/src/plugins/community/api.test.ts`、`CommunityPanel.browser.test.tsx`（游客看消息和登录入口、
  发一条消息只发一次、头条在浏览器打开、验证码登录和自动填邮箱、浏览器登录的等待、取消、失败和关掉面板后接着等）。
  ReadmeX 那边：`tests/mobile-native.test.ts`（Duolo 的回环回调）、`tests/integration/native-email-auth.test.ts`（验证码登录）。
