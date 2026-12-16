import { useEffect, useState } from "react";
import { ExternalLink } from "lucide-react";
import { errorMessage, useI18n } from "../../i18n";
import type { CommunityApi, Headline } from "./api";

/** Fetched again after this long, not each time the tab opens. */
const FRESH_MS = 10 * 60 * 1000;
/** The last headlines, kept while Duolo runs, with when and in which language they came. */
let cache: { at: number; locale: string; items: Headline[] } | null = null;

/** ReadmeX's top stories of the day; one opens on ReadmeX in the browser. */
export function Headlines({ api }: { api: CommunityApi }) {
  const { t, locale } = useI18n();
  const fresh = cache && cache.locale === locale && Date.now() - cache.at < FRESH_MS ? cache.items : null;
  const [items, setItems] = useState<Headline[] | null>(fresh);
  const [error, setError] = useState<string | null>(null);

  const load = () => {
    setError(null);
    api.headlines().then((list) => {
      cache = { at: Date.now(), locale, items: list };
      setItems(list);
    }, (e) => setError(errorMessage(t, e)));
  };
  useEffect(() => {
    if (!fresh) load();
  }, [api, locale]);

  if (error) {
    return (
      <div className="community-empty">
        <p>{error}</p>
        <button className="btn small" onClick={load}>{t("community.retry")}</button>
      </div>
    );
  }
  if (!items) return <div className="community-empty dim">{t("common.pleaseWait")}</div>;
  if (!items.length) return <div className="community-empty dim">{t("community.noHeadlines")}</div>;
  return (
    <div className="community-news">
      <p className="community-news-note dim">{t("community.headlinesNote")}</p>
      <ol>
        {items.map((item, i) => (
          <li key={item.id}>
            <button className="community-news-item" title={item.url} onClick={() => void api.open(item.url).catch(() => {})}>
              <span className="community-news-rank">{i + 1}</span>
              <span className="community-news-text">
                <span className="community-news-title">{item.title}</span>
                {item.source && <span className="community-news-source dim">{item.source}</span>}
              </span>
              <ExternalLink className="community-news-open" size={12} strokeWidth={1.75} />
            </button>
          </li>
        ))}
      </ol>
    </div>
  );
}
