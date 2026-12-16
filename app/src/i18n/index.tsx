// 多语言：界面上的所有文字都通过 t() 取，不在组件里写死。
// 语言包在仓库根目录的 locales/*.json，桌面界面、原生菜单、命令行和终端界面共用。规范见 docs/i18n.md。

import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";

import en from "../../../locales/en.json";
import { localizeKeys } from "../lib/platform";
import { withPluginName } from "../lib/pluginNames";

/** 英文是基准语言：所有键都先加在 locales/en.json，其他语言必须提供同样的键。 */
export type MessageKey = keyof typeof en;
export type Messages = Record<MessageKey, string>;

/**
 * Supported languages. `name` is written in that language, for the language menu. English is part of the app (every
 * other language falls back to it); the others are loaded when chosen ([`loadLocale`]): together they are two thirds of
 * the UI's code, and the window would parse them all before showing anything.
 */
export const LOCALES = [
  { code: "en", name: "English" },
  { code: "zh-CN", name: "简体中文" },
  { code: "zh-TW", name: "繁體中文" },
  { code: "ja", name: "日本語" },
  { code: "ko", name: "한국어" },
  { code: "es", name: "Español" },
  { code: "fr", name: "Français" },
  { code: "de", name: "Deutsch" },
  { code: "pt-BR", name: "Português (Brasil)" },
  { code: "ru", name: "Русский" },
  { code: "it", name: "Italiano" },
  { code: "tr", name: "Türkçe" },
  { code: "vi", name: "Tiếng Việt" },
  { code: "id", name: "Bahasa Indonesia" },
] as const satisfies readonly { code: string; name: string }[];

export type Locale = (typeof LOCALES)[number]["code"];
/** 用户的选择：跟随系统，或者某种语言。 */
export type LanguagePref = "auto" | Locale;

const isLocale = (code: string): code is Locale => LOCALES.some((l) => l.code === code);

const packs = import.meta.glob<Messages>(["../../../locales/*.json", "!../../../locales/en.json"], { import: "default" });
const loaded: Partial<Record<Locale, Messages>> = { en };

/** Loads a language's messages once; until then (or if it fails) its text is the English. */
export async function loadLocale(locale: Locale): Promise<void> {
  if (loaded[locale]) return;
  const load = packs[`../../../locales/${locale}.json`];
  if (load) loaded[locale] = await load();
}

/** The language setting and the system's, read before the first render so the window opens in the right language. */
let initial: { pref: LanguagePref; system: Locale } | null = null;

export async function loadInitialLocale(): Promise<void> {
  const [saved, tags] = await Promise.all([
    invoke<string>("get_language").catch(() => "auto"),
    invoke<string[]>("system_languages").catch(() => [] as string[]),
  ]);
  const pref: LanguagePref = saved === "auto" || isLocale(saved) ? (saved as LanguagePref) : "auto";
  const system = matchLocale(tags.length > 0 ? tags : browserLanguages());
  await loadLocale(pref === "auto" ? system : pref).catch(() => {});
  initial = { pref, system };
}

/** 把系统语言（如 `zh-Hans-CN`、`pt-PT`、`en-GB`）对应到支持的语言，找不到时用英文。 */
export function matchLocale(tags: readonly string[]): Locale {
  for (const raw of tags) {
    const tag = raw.toLowerCase();
    if (tag.startsWith("zh")) {
      return /hant|tw|hk|mo/.test(tag) ? "zh-TW" : "zh-CN";
    }
    if (tag.startsWith("pt")) return "pt-BR";
    const base = tag.split("-")[0];
    const hit = LOCALES.find((l) => l.code.toLowerCase() === base);
    if (hit) return hit.code;
  }
  return "en";
}

const browserLanguages = () => (navigator.languages?.length ? navigator.languages : [navigator.language]);

export type Translate = (key: MessageKey, vars?: Record<string, string | number>) => string;

/**
 * `{count|file|files}` in a message picks the word for that number: the "one" form and the rest, or in Russian
 * one, few and many. The number itself is still written as `{count}`. Same rule as `plural_form` in
 * crates/duolo-core/src/i18n.rs and the phone's `Localizer`.
 */
export function pluralForm(locale: string, n: number, forms: string[]): string {
  const [one, few, many] = forms;
  if (locale === "ru" && forms.length >= 3) {
    if (n % 10 === 1 && n % 100 !== 11) return one;
    return n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? few : many;
  }
  // French and Portuguese count 0 as one too.
  const single = locale === "fr" || locale === "pt-BR" ? n <= 1 : n === 1;
  return single ? one : forms[forms.length - 1];
}

/** Fills `{name}` with its value and `{name|one|other}` with the word for that number. */
export function fill(locale: string, text: string, vars: Record<string, string | number>): string {
  return text
    .replace(/\{(\w+)\|([^{}]*)\}/g, (m, name: string, forms: string) =>
      name in vars ? pluralForm(locale, Number(vars[name]), forms.split("|")) : m,
    )
    .replace(/\{(\w+)\}/g, (m, name: string) => (name in vars ? String(vars[name]) : m));
}

function translator(locale: Locale): Translate {
  const messages = loaded[locale] ?? en;
  return (key, vars) => {
    // 文案里的快捷键按 macOS 写（⌘⇧R），在 Windows / Linux 上换成 Ctrl+Shift+R。
    const text = localizeKeys(messages[key] ?? en[key] ?? key);
    return vars ? fill(locale, text, vars) : text;
  };
}

interface I18n {
  locale: Locale;
  pref: LanguagePref;
  t: Translate;
  setPref(pref: LanguagePref): void;
}

const Context = createContext<I18n>({ locale: "en", pref: "auto", t: translator("en"), setPref: () => {} });

export function I18nProvider({ children }: { children: ReactNode }) {
  const [pref, setPrefState] = useState<LanguagePref>(() => initial?.pref ?? "auto");
  const [system] = useState<Locale>(() => initial?.system ?? matchLocale(browserLanguages()));

  const locale: Locale = pref === "auto" ? system : pref;

  // 菜单和审阅结论跟着界面语言走。
  useEffect(() => {
    document.documentElement.lang = locale;
    invoke("apply_locale", { locale }).catch(() => {});
  }, [locale]);

  const setPref = useCallback((next: LanguagePref) => {
    // Switch once its messages are here, so the window doesn't show English in between.
    void loadLocale(next === "auto" ? system : next)
      .catch(() => {})
      .then(() => setPrefState(next));
    invoke("set_language", { language: next }).catch(() => {});
  }, [system]);

  const value = useMemo(() => ({ locale, pref, t: translator(locale), setPref }), [locale, pref, setPref]);
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

export const useI18n = () => useContext(Context);
export const useT = () => useContext(Context).t;

/** A backend command's error code (`UserError`), or null when it has none. */
export function errorCode(err: unknown): string | null {
  return err && typeof err === "object" && "code" in err ? String((err as { code: unknown }).code) : null;
}

/** 后端命令的错误：有错误码时按当前语言显示，否则显示通用文案和英文详情。 */
export function errorMessage(t: Translate, err: unknown): string {
  if (err && typeof err === "object" && "code" in err) {
    const raw = err as { code: string; params?: Record<string, string>; message?: string };
    const { message } = raw;
    // A plugin's own words, already in the user's language.
    if (raw.code === "plain" && message) return message;
    // Plugin errors name the plugin, not its id.
    const { code, params } = withPluginName(raw.code, raw.params);
    const key = `error.${code}` as MessageKey;
    if (code !== "internal" && key in en) return t(key, params);
    return t("error.internal", { message: message ?? "" });
  }
  // 前端自己给出的提示已经是当前语言的句子，原样显示。
  if (typeof err === "string") return err;
  return t("error.internal", { message: String(err) });
}
