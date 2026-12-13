# 性能：没人操作时不花钱

目标：窗口在前台、几个 Agent 在跑、用户不操作时，Duolo 整体（含它启动的子进程）CPU 和 GPU 都在个位数。

这份文档来自一次实际的排查（#172）：0.2.32 上 6 个任务挂着 Agent，界面每帧重画，后台每秒起十几个 git，
合计约 120% CPU、14% GPU；修完是 7% CPU、0% GPU。两个原因都不显眼，下面的规矩就是为了不再犯。

## 怎么量

- **算上子进程**。一个应用是主进程、WebKit 的 GPU 进程和内容进程（Windows 上是 WebView2 的几个进程）。
  主进程起的短命子进程（git）量的时候早就退出了，只数还活着的进程会漏掉它们；它们的 CPU 记在主进程的
  `child_user_time` / `child_system_time`（rusage）里。#172 里漏掉的这部分是大头：主进程自己 4%，它起的 git 79%。
- **按进程拆开看**，原因各不相同：
  - WebKit GPU 进程和内容进程高：界面在重画，看下面"界面"一节；
  - 主进程的子进程高：后台在起进程，按命令行数一数是谁（每 5 ms 看一次 `ps -axo pid=,ppid=,args=`，
    记下父进程是 Duolo 的）；
  - 主进程自己高：轮询循环或锁上的活儿。
- **修改前后在同样条件下比**：都用 release 构建（debug 版的 Rust 没优化），窗口状态一样（前台 / 后台 / 隐藏），
  任务数和在写的 Agent 数一样，先放两三分钟再量 60 秒。
- **不动自己正在用的 Duolo**：用另一个名字和 bundle id 打包，配一个全新的 `DUOLO_HOME`，两份可以同时开：
  `pnpm tauri build --bundles app --config '{"productName":"Duolo After","identifier":"io.duolo.perf.after"}'`。
  `config.toml` 里把 Agent 的 `command` 换成一个假脚本（每秒输出一行算"在写"，打个提示符等着算"空闲"），
  负载就能重现。不带 `DUOLO_HOME` 运行任何 Duolo 二进制都会改写 `~/.duolo/bin/duolo`。
- 工具：`scripts/measure-resources.py Duolo --by-process`（CPU、GPU、唤醒次数，含回收的子进程；`--by-process`
  每个进程一行，子进程的 CPU 单独列出来；两份同名的应用用主进程的 pid 区分）；
  Safari Web Inspector 的 Timelines（Rendering Frames、Layout & Rendering）看谁在触发重画；
  系统的"减弱动态效果"或临时去掉某个动画做对照。

## 后台的周期性工作

起一个进程不便宜：一个 git 要 10–20 ms CPU。**每 N 秒 × 每个任务 × 每次几个进程**，任务一多就是每秒十几个。
加周期性的工作前先把这笔账算出来，写在注释里。

- **只在结果可能变的时候算**。改动统计（`duolo-engine/src/diffs.rs`）按需要分级：Agent 在写或用户正看着的
  （`Need::Live`）从 10 秒起，最长 30 秒；其他的（包括窗口隐藏时、没人看的定时检查）最长 5 分钟。结果没变就把
  间隔翻倍，Agent 重新开始写时退回 10 秒（`Diffs::wake`）。
- **有信号就马上算**，而不是靠缩短间隔去追：Agent 一轮结束（`Diffs::touch`）、git 有了动作
  （`duolo_git::refs_stamp`）。两次之间仍至少隔 3 秒。
- **先用不起进程的便宜检查决定要不要做贵的**。`refs_stamp` 读 HEAD 和分支指针的内容（提交号），再看 packed-refs、
  config 和 `FETCH_HEAD` 的修改时间、大小、ctime 和 inode，不起 git。照 Orca 的做法：能读内容的不看时间；
  文件刚写过不到 2 秒的戳记不拿来证明"没变"（FAT 和网络盘的时间只精确到 2 秒，两次写入可能分不出来）。
  信号要挑会改变结果的：不看 index，暂存不改变统计，而编辑器每次 `git status` 都会重写它，看了它就又回到每 3 秒
  一次。
- **能沿用的中间结果就沿用，但要有期限**：戳记没变时沿用比较的起点（fork point），最多 1 分钟，因为戳记盖不全它依赖的
  refs（别的远程、基准分支删掉后退回的默认分支）；出错退回的结果不沿用，否则一次偶发失败会变成长期错误；开始统计前
  重读一次戳记。index 的位置从 git 目录直接算，不问 `git rev-parse`。
- **单次的开销也要量，别只数次数**：用 `GIT_TRACE2_EVENT=<文件>` 启动应用，能记下每次 git 调用和它的耗时。
  #172 里统计频率已经对了，git 仍占 8%：`snapshot_tree` 每次从真 index 复制一份临时 index，刷新过的文件信息
  随临时文件丢掉；新检出的 worktree 里文件和 index 同一时刻写成（racily clean），每次 `add -A` 都把所有文件
  重新算哈希（176 ms，手动跑只要 40 ms）。现在链接 worktree 留一份"只刷新了文件信息"的真 index（`update-index
  --refresh`），真 index 一变就重建，下次从它开始。
- **缓存只能省时间，不能改结果**：上面那份 index 起初直接留下 `add -A` 之后的样子，结果跟踪的文件、忽略规则、
  `git gc` 保护的对象都和真 index 不一样了（新加进 `.gitignore` 的 `.env` 照样进快照，`add -f` 的文件漏掉，
  gc 之后树里缺文件）。缓存的东西要和原来的输入等价，有疑问就以原来的为准；同理，要拿来做决定（比如自动归档）
  的结果，动手前直接再算一次，别用几分钟前的缓存。缓存用不了时（目录写不进、被同时进行的另一次换掉）退回原来的
  做法，不能退成一个更差的（比如从空的 index 开始）。
- **慢的少做**：间隔至少是上次耗时的 5 倍，大仓库不会被一直压着。
- **不用文件监听代替轮询**：Linux 上监听装满 `node_modules` 的目录代价很大，三个平台也各不相同。
  Orca 用监听加 60 秒兜底，T3 Code 用一轮结束触发加翻倍退避，Duolo 取后者。
- 窗口隐藏时降级；界面的轮询用 `pollVisible`，看不见就停。

## 界面

- **无限动画只动整个元素的 `transform` / `opacity`**：作用在 HTML 元素或整个 `<svg>` 上，浏览器交给合成层
  （macOS 的 Core Animation，WebView2 和 WebKitGTK 的合成线程），不用重画。
- **不动 SVG 里面的元素**：`<path>`、`<circle>` 上的 `transform`，以及 `stroke-dashoffset`、`width`、`background`、
  `box-shadow`、`filter` 这类属性的动画，每帧都要重画整个图层，而且每个运行中的任务一份。
  #172 的侧边栏转圈就是转 SVG 里的弧，改成转整个 `<svg>`（背景圆是对称的，看起来一样）后，
  WebKit GPU 进程从 22% CPU / 14% GPU 降到 0.1% / 0%。
- **看不见的不跑**：窗口隐藏时 `html[data-page-hidden]` 暂停循环动画（`styles.css` 末尾的列表，新的循环动画要加进去）；
  折叠的分组不渲染行；`prefers-reduced-motion` 下停掉。
- 新加的循环动画写一个浏览器测试（参照 `visibility.browser.test.tsx` 里的转圈测试）：动画在哪个元素上、
  窗口隐藏时暂停。
