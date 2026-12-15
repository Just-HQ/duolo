# 手机端登录

手机端**默认必须登录**才能配对电脑，支持 Apple（iOS）、Google、GitHub、邮箱验证码。服务端用 better-auth。

## 为什么

加登录之前，电脑在后台自动领一个匿名身份，手机扫码后直接用电脑那个匿名用户，"账号"其实就是"一台电脑"：
多台电脑之间没有关系，语音额度、防刷只能按匿名身份和 IP 算，设备也只能在每台电脑上管。有了账号以后，一个人的电脑和手机在一个账号下，
可以在手机上退出、删除账号（App Store 5.1.1(v) 要求能在应用内删除）。

**登录不替代扫码**：账号决定"设备是谁的"，扫码决定"信任哪台电脑的公钥"。只凭登录就相信服务器给的公钥，服务器（或拿到账号的人）就能冒充电脑。
所以换了手机仍然要重新扫码。

## 参考：T3 Code

T3 Code 没有用 better-auth：云端身份用 Clerk（T3 Connect），本地/局域网用一次性配对链接，两条路独立。借鉴了两点：
原生端登录走系统浏览器加 PKCE；长期令牌不放进地址。Clerk 是托管服务，自托管和国内服务都用不了，所以照原来的 better-auth 扩展。

## 定下来的

1. 只有手机必须登录。电脑本地使用不用登录（匿名照旧，能用语音）；登录的手机和它配对时，服务器把电脑的匿名用户**并入**手机的账号，
   电脑的令牌不变、不用重连。电脑已经在别的账号下时，配对回 `pairingOtherAccount`。电脑上的登录入口以后再做。
2. 邮件走 SMTP（`SMTP_URL`），哪家都能用（SES、Resend、阿里云邮件推送）。国内服务暂不加微信登录。
3. 换手机时重新扫码，不做"在旧设备上确认"。

## 服务端

- `server/src/auth.ts`：better-auth 加上 Google、GitHub、Apple（各自配了才启用），同一个已验证邮箱的几种登录进同一个账号
  （`accountLinking`）。只认第三方自己说验证过的邮箱：GitHub 会给出用户没确认过的邮箱，谁都能把别人的邮箱加到自己的 GitHub 上。
  没验证过的邮箱既不并入已有账号，也不新建账号（否则邮箱的主人以后用验证码登录，进的是别人绑着 GitHub 的账号）。
  第三方给的访问令牌登录后用不到，加密保存（`encryptOAuthTokens`）。`REVIEW_EMAIL` / `REVIEW_CODE` 给应用审核用：
  这个邮箱总是这个验证码，不发邮件。
- 验证码：6 位，10 分钟有效，每个码最多试 5 次；每个 IP 每分钟最多发 3 次（better-auth），每个邮箱每小时最多发 5 次
  （不管从哪里请求，回 `tooManyCodes`），防的是给别人的邮箱狂发和换着码猜。
- `server/src/account.ts`：
  - `GET /v1/account/options` → `{ required, methods }`。`AUTH_REQUIRED` 默认 `true`。国内服务不配 Google、GitHub 就只给邮箱。
  - Google、GitHub 在手机的系统浏览器里登录：手机生成 `verifier`，打开 `/v1/account/native/start?provider=…&challenge=<SHA-256(verifier)>`；
    服务器调 better-auth 的 `signIn.social`，回调后到 `/v1/account/native/done`：结束浏览器里的会话，给手机另建一个，记在这次登录下，
    浏览器跳到 `duolo://signed-in?flow=…`；手机 `POST /v1/account/native/exchange { flow, verifier }` 领走令牌，只能领一次，
    `verifier` 不对就作废。所以别的应用抢注了 `duolo://` 也拿不到会话，令牌也不出现在地址里。
  - 第三方的回调落在 `PUBLIC_URL`，better-auth 在那里核对浏览器的 state cookie。手机可能用别名打开 `start`（`duolo.ottermind.cn`
    和 `duo.ottermind.cn` 是同一个集群），所以 `start` 总是先跳到 `PUBLIC_URL` 的 `/v1/account/native/begin`，在那里种下 cookie、
    再去第三方。
  - 国内服务器访问不了 Google：设 `OUTBOUND_PROXY` 后，`OUTBOUND_PROXY_DOMAINS`（默认 Google、GitHub）的请求走这个 HTTP 代理，
    别的照旧直连（`server/src/proxy.ts`）。
  - Apple 用 iPhone 系统的按钮拿身份令牌，直接 `POST /v1/auth/sign-in/social`（带 nonce）。
  - `POST /v1/account/adopt { token }`：登录前配对的电脑，凭手机连它的令牌并入账号。
  - `POST /v1/account/sign-out`、`GET /v1/account`、`DELETE /v1/account`（删掉账号的设备、会话、数据；电脑会重新匿名登录）。
- 配对（`POST /v1/pairings/claim`）：带着非匿名的登录时，先把电脑的匿名用户并入账号（检查通过才用掉配对码），再给手机另建一个这台电脑专用的会话；
  `AUTH_REQUIRED` 时不登录回 `signInRequired`。
- 并入时设备换了用户，服务器用关闭码 4002 让它们重连（不是 4401：那是被解除），连在别的实例上的也一样。
- 测试：`server/test/account.test.ts`。

## 手机端

两端行为一致，样例在 `mobile/contract/signin.json`（校验串、浏览器起点、回到应用的链接）。

- 打开应用时问当前电脑的服务器（没有电脑时是应用自带的地址）要不要登录，要就停在登录页；答案存下来，下次打开不闪。
  每次回到前台再问一次，并查登录是否还有效，失效就回到登录页。
- 扫到另一台要求登录的服务器的码时，在确认页里登录，登录完自动连接。
- 账号令牌一台服务器一个，存在钥匙串 / 系统密钥库，和电脑的令牌分开；配对时带上，电脑并入账号。登录前配对的电脑登录后逐台 `adopt`。
- 设置里显示账号的邮箱；退出登录同时断开这台服务器上的电脑（它们属于这个账号），删除账号要确认。
- iOS 用 `ASWebAuthenticationSession`，Android 用系统浏览器，`duolo://signed-in` 回到应用（`AndroidManifest.xml` 的 intent-filter）。
  Android 不显示 Apple。

## 上线

1. 先部署这一版服务端，设 `AUTH_REQUIRED=false`：新接口都能用，但手机还不必登录，旧版应用照常配对。
   同时配好 `SMTP_URL`、`MAIL_FROM`，以及要提供的 Google / GitHub OAuth 应用（回调 `$PUBLIC_URL/v1/auth/callback/google|github`；
   国内集群的 `PUBLIC_URL` 是 `https://duolo.ottermind.cn`，登录时浏览器里看到的就是它；配 Google 要同时配 `OUTBOUND_PROXY`）、
   `APPLE_APP_BUNDLE_ID=io.duolo.app`、`REVIEW_EMAIL` / `REVIEW_CODE`。
   Apple Developer 里给 `io.duolo.app` 打开 Sign in with Apple，并重新生成描述文件（2026-12-15 已做）。
2. 发新版应用。提交审核时在备注里写上审核账号的邮箱和验证码。
3. 新版普及后去掉 `AUTH_REQUIRED=false`（默认要求登录）。旧版应用这时扫码会失败，要更新应用。
   已配对的手机照常能用；新版打开会先要求登录，登录后它的电脑自动并入账号，不用重新扫码。

## 以后

- 电脑上显示属于哪个账号，以及在电脑上登录、离开账号。
- 国内服务的微信登录。
