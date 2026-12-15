// Sign-in, with the open-source better-auth.
//
// - Email codes (email-otp plugin): enter an address, get a 6-digit code, sign in; the first sign-in signs up.
// - Google, GitHub (in the system browser, see account.ts) and Apple (the iPhone's own button, an id token); each is
//   offered only when configured. The same verified email is the same account, whichever way it signs in.
// - Tokens (bearer plugin): desktops and phones send `Authorization: Bearer <token>` instead of cookies.
// - Anonymous (anonymous plugin): a desktop uses voice input and pairs without signing up; a signed-in phone that
//   pairs with it takes it into its account (see account.ts).
// - One session per device; pairing gives the phone a session of its own (see app.ts).
//
// The user, session, account and verification tables are better-auth's, migrated in db.ts.

import { betterAuth, type BetterAuthOptions } from "better-auth";
import { anonymous, bearer, emailOTP } from "better-auth/plugins";
import type { Pool } from "pg";

import type { Config } from "./config.js";
import { matchLocale, t } from "./i18n.js";
import type { Mailer } from "./mailer.js";

/** 验证码有效期（秒）。 */
const OTP_TTL_SECONDS = 10 * 60;

/** The ways to sign in this server offers, as phones show them (`GET /v1/account/options`). */
export function signInMethods(config: Config) {
  const { google, github, apple } = config.account;
  return [
    ...(apple.bundleId ? ["apple"] : []),
    ...(google.clientId && google.clientSecret ? ["google"] : []),
    ...(github.clientId && github.clientSecret ? ["github"] : []),
    "email",
  ];
}

function socialProviders(config: Config): BetterAuthOptions["socialProviders"] {
  const { google, github, apple } = config.account;
  return {
    ...(google.clientId && google.clientSecret ? { google: { ...google, prompt: "select_account" as const } } : {}),
    ...(github.clientId && github.clientSecret ? { github } : {}),
    ...(apple.bundleId ? { apple: { clientId: apple.clientId, clientSecret: apple.clientSecret, appBundleIdentifier: apple.bundleId } } : {}),
  };
}

export function authOptions(config: Config, pool: Pool, mailer: Mailer): BetterAuthOptions {
  const { reviewEmail, reviewCode } = config.account;
  const isReview = (email: string) => reviewEmail !== "" && email.trim().toLowerCase() === reviewEmail;
  return {
    database: pool,
    secret: config.authSecret,
    baseURL: config.publicUrl,
    basePath: "/v1/auth",
    // 设备会话长期有效，用一次就顺延；在别的设备上可以单独解除。
    session: { expiresIn: 60 * 60 * 24 * 90, updateAge: 60 * 60 * 24 },
    socialProviders: socialProviders(config),
    // Signing in with Google, GitHub or Apple to an address that has an account already (from an email code, say)
    // joins that account, but only when the provider says it has verified the address: GitHub, for one, gives
    // addresses its user hasn't confirmed, and anyone can add someone else's. The providers' own tokens aren't used
    // after signing in; they are kept encrypted.
    account: { accountLinking: { enabled: true }, encryptOAuthTokens: true },
    // Nor does such an address make a new account, which its owner would sign in to later with a code, the other
    // account still in it. Email codes make verified users; anonymous ones (computers) have no real address.
    databaseHooks: {
      user: {
        create: {
          before: async (user) => {
            if (!user.emailVerified && !(user as { isAnonymous?: boolean | null }).isAnonymous) return false;
          },
        },
      },
    },
    plugins: [
      emailOTP({
        otpLength: 6,
        expiresIn: OTP_TTL_SECONDS,
        allowedAttempts: 5,
        storeOTP: "hashed",
        // App review signs in with a code it was given beforehand.
        generateOTP: ({ email }) => (isReview(email) ? reviewCode : undefined),
        async sendVerificationOTP({ email, otp }, ctx) {
          if (isReview(email)) return;
          // 邮件按请求里的 Accept-Language 选语言。
          const locale = matchLocale(ctx?.headers?.get("accept-language") ?? ctx?.request?.headers.get("accept-language"));
          const minutes = OTP_TTL_SECONDS / 60;
          // 不等邮件发完再返回，避免从耗时上看出邮箱是否存在。
          void mailer
            .send({
              to: email,
              subject: t(locale, "email.codeSubject", { code: otp }),
              text: t(locale, "email.codeBody", { code: otp, minutes }),
            })
            .catch((err) => console.error("[mail] send failed", err));
        },
      }),
      bearer(),
      anonymous(),
    ],
  };
}

export function createAuth(config: Config, pool: Pool, mailer: Mailer) {
  return betterAuth(authOptions(config, pool, mailer));
}

export type Auth = ReturnType<typeof createAuth>;
