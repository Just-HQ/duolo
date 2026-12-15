# 手机端登录（草稿，待定稿）

目标：手机端**默认必须登录**，支持 Google、GitHub、邮箱验证码。服务端继续用已有的 better-auth。

## 现状

- 服务端已经是 better-auth（`server/src/auth.ts`）：邮箱验证码（`emailOTP`）、令牌（`bearer`）、匿名（`anonymous`）。
- 电脑端从不让用户登录：后台自动领一个**匿名身份**（`duolo-link` 的 `sign_in_anonymous`）。
- 手机端也没有登录：扫电脑的二维码，`POST /v1/pairings/claim` 直接给**电脑那个匿名用户**建一个会话。
  所以"账号"实际上是"一台电脑"：两台电脑就是两个匿名用户，手机为每台电脑各存一份令牌。
- 二维码里有电脑的公钥和 `secret`，端到端加密的信任来自扫码，服务器换不了公钥。
- 邮件没有接真正的服务：`main.ts` 用的是 `ConsoleMailer`，验证码只打在日志里。

## 要不要加

要。现在缺的东西都要靠账号解决：

| 问题 | 有账号以后 |
|---|---|
| 换手机、重装应用，每台电脑都得重新扫码 | 登录后列出账号下的电脑，密钥按下面"信任"一节恢复 |
| 多台电脑各是一个匿名用户，彼此无关 | 一个账号下的所有电脑、手机 |
| 语音额度、防刷只能按匿名身份和 IP 算 | 按真实用户算，匿名额度可以收紧 |
| 设备管理只能在每台电脑上做 | 账号级的设备列表、远程解除 |

**登录不替代扫码**：账号决定"是谁的设备"，扫码决定"信任哪台电脑的公钥"。只靠登录就把服务器给的公钥当真，
服务器（或拿到账号的人）就能冒充电脑。

## T3 Code 怎么做的（参考）

T3 Code 没有用 better-auth：云端身份用 Clerk（T3 Connect），本地/局域网用一次性配对链接（`t3code://pair`），
两条路独立。值得借的两点：

1. 环境（电脑）自己签发会话、自己检查权限，中转"看不到会话令牌"；配对给的会话 30 天不用就过期。
2. 原生端登录走系统浏览器 + PKCE；WebSocket 用一次性票据，不把长期令牌放进地址。

我们的结构接近：中转只转密文、信任来自扫码。所以照现在的 better-auth 扩展即可，不必换 Clerk
（Clerk 是托管服务，自托管和国内服务都用不了）。

## 方案

### 服务端（better-auth）

```ts
socialProviders: {
  google: { clientId, clientSecret },   // 环境变量为空就不启用
  github: { clientId, clientSecret },
  apple:  { clientId, clientSecret },   // iOS 上架必需，见下
},
account: { accountLinking: { enabled: true, trustedProviders: ["google", "github", "apple", "email-otp"] } },
plugins: [emailOTP(...), bearer(), anonymous({ onLinkAccount }), oneTimeToken()],
```

- 同一邮箱的 Google / GitHub / 邮箱验证码进同一个账号（GitHub 只认已验证的主邮箱）。
- 新增 `GET /v1/auth/options` → `{ required, providers: ["email", "google", "github", "apple"] }`。
  手机按它显示登录按钮：国内服务只配邮箱（Google、GitHub 在国内打不开），自托管没配邮件服务时可以关掉 `required`。
- `AUTH_REQUIRED`（默认 `true`）：为真时 `pairings/claim` 要求请求带着**已登录、非匿名**的会话。
- 邮件：实现 `Mailer`（Resend / SES / 阿里云邮件推送二选一，国内服务单独配），这是"必须登录"的前提。

### 原生应用的 OAuth（Swift / Kotlin，不用 Expo 插件）

1. 手机生成 `verifier`，打开系统浏览器（iOS `ASWebAuthenticationSession`，Android Custom Tabs）到
   `/v1/auth/native/start?provider=github&challenge=<S256(verifier)>`。
2. 服务端调 better-auth 的 `signIn.social`，回调落到 `/v1/auth/native/done`：用 `oneTimeToken` 生成一次性令牌
   （1 分钟、用一次），和 `challenge` 绑在一起，重定向到 `duolo://auth?ott=...`。
3. 手机 `POST /v1/auth/native/exchange { ott, verifier }` 换成长期的 bearer 令牌，存钥匙串。

重定向里只放一次性令牌，并且要有 `verifier` 才换得到：Android 上别的应用抢注 `duolo://` 也拿不走会话。
iOS 的 Apple 登录用原生按钮拿 `idToken`，直接 `signIn.social({ provider: "apple", idToken })`。
邮箱验证码不经过浏览器，直接调现有接口。

### 手机端流程

- 首次打开：登录页（Apple / Google / GitHub / 邮箱，按 `/v1/auth/options` 显示）→ 登录后是"连接电脑"（扫码）。
- 已登录、换了手机：列出账号下的电脑，**仍要扫一次该电脑的码**拿公钥（或者以后做"已有设备确认"，见待定 3）。
- 扫码时手机带着自己的令牌调 `claim`：电脑还是匿名用户的，服务器把这台电脑（设备、会话、信箱、图片、语音用量）
  **并入手机登录的账号**，电脑的令牌不变、不用重连，电脑设置里显示"已关联到 xx@yy"。
  电脑已经属于别的账号的，回 `pairingOtherAccount`。
- 设置里加"账号"：邮箱、登录方式、退出登录、**删除账号**（App Store 5.1.1(v) 要求能在应用内删账号）。

### 老用户迁移

已配对的手机拿的是匿名用户的会话。更新后：

1. 服务器先保持 `AUTH_REQUIRED=false`，新版手机提示"登录以保留你的电脑"，旧令牌照常可用。
2. 手机带着旧令牌登录：`onLinkAccount` 把匿名用户名下的设备、会话都挪到正式账号，不用重新扫码；
   手机连着多台电脑（多个匿名用户）时逐个并入。
3. 新版普及后再把 `AUTH_REQUIRED` 设为 `true`。旧版手机这时扫码会失败，提示更新应用（错误码 `signInRequired`）。

### 上架合规

- **iOS 用了 Google / GitHub 登录，就必须同时提供 Sign in with Apple**（App Store 4.8）。
- 必须能在应用内删除账号（5.1.1(v)）。
- 审核：现在的 `/review-demo` 不需要登录；必须登录后要给审核员一个演示账号（固定邮箱 + 固定验证码，只在演示工作区生效）。
- 隐私政策补上：收集邮箱、第三方登录拿到的姓名和头像。

## 工作量（粗估）

| 部分 | 内容 |
|---|---|
| 服务端 | 社交登录配置、`options`/`native/*` 接口、`claim` 要求登录和并入、账号删除、真实邮件、测试 |
| iOS / Android | 登录页、浏览器登录、Apple 登录（iOS）、账号设置、删除账号；`mobile/contract` 加样例，两端一起改 |
| 电脑端 | 设置里显示关联的账号；可选：电脑上也能登录（待定 1） |
| 运维 | Google / GitHub / Apple 的 OAuth 应用、回调地址、邮件服务的发信域名 |
| 文案 | 14 种语言 |

## 待定

1. "默认必须登录"只管手机，还是电脑也要登录？建议：电脑本地使用不要求登录（匿名照旧，能用语音），
   **连手机的那一刻**通过扫码并入手机的账号；电脑设置里另给一个可选的登录入口。
2. 邮件服务用哪家；国内服务除了邮箱要不要加微信登录。
3. 换手机时，要不要支持"在已登录的旧设备上点确认"代替重新扫码（需要旧设备把电脑公钥转交，额外设计）。
