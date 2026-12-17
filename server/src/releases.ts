// The latest desktop release on GitHub, so the website can link straight to an installer.
//
// Installer names carry the version (Duolo_0.2.38_universal.dmg), so `/download/<package>` asks GitHub's
// `latest.json` (the updater's manifest) for it and redirects to the file. Pages show the version once it is known
// and never wait for it. When GitHub can't be reached, a link goes to the release page instead.

export const REPO = "https://github.com/OtterMind/duolo";
export const RELEASES = `${REPO}/releases/latest`;

/** Every package the website links to, by the name in its URL; `{v}` is the version. */
export const PACKAGES = {
  "mac": "Duolo_{v}_universal.dmg",
  "mac-app": "Duolo.app.tar.gz",
  "windows": "Duolo_{v}_x64-setup.exe",
  "windows-msi": "Duolo_{v}_x64_en-US.msi",
  "appimage": "Duolo_{v}_amd64.AppImage",
  "appimage-arm64": "Duolo_{v}_aarch64.AppImage",
  "deb": "Duolo_{v}_amd64.deb",
  "deb-arm64": "Duolo_{v}_arm64.deb",
  "rpm": "Duolo-{v}-1.x86_64.rpm",
  "rpm-arm64": "Duolo-{v}-1.aarch64.rpm",
  "cli": "duolo-{v}-linux-x86_64.tar.gz",
  "cli-arm64": "duolo-{v}-linux-aarch64.tar.gz",
  "apk": "Duolo-{v}.apk",
} as const;
export type Package = keyof typeof PACKAGES;

/** How long a version is trusted, and how long to wait after GitHub didn't answer. */
const FRESH_MS = 10 * 60_000;
const RETRY_MS = 60_000;
const TIMEOUT_MS = 5_000;

export class Releases {
  private version: string | null = null;
  private retryAt = 0;
  private pending: Promise<string | null> | null = null;

  constructor(
    private readonly fetcher: typeof fetch = (input, init) => fetch(input, init),
    private readonly now: () => number = Date.now,
  ) {}

  /** The version as last read, without waiting; starts a new read when it is old. */
  known(): string | null {
    if (this.stale()) void this.latest();
    return this.version;
  }

  /** The latest version, read again when the last read is old; the last one known when GitHub doesn't answer. */
  async latest(): Promise<string | null> {
    if (!this.stale()) return this.version;
    this.pending ??= this.read().finally(() => (this.pending = null));
    return this.pending;
  }

  /** Where `/download/<name>` sends the browser: the file of the latest release, or the release page. */
  async url(name: Package): Promise<string> {
    const file = PACKAGES[name];
    if (!file.includes("{v}")) return `${RELEASES}/download/${file}`;
    // Serve the last good version while a single refresh is pending. Limit a cold redirect's wait, too.
    const version = this.known() ?? await Promise.race([
      this.latest(),
      new Promise<null>(resolve => setTimeout(() => resolve(null), 500).unref()),
    ]);
    return version ? `${REPO}/releases/download/v${version}/${file.replace("{v}", version)}` : RELEASES;
  }

  private stale() {
    return this.now() >= this.retryAt;
  }

  private async fetchVersion(): Promise<unknown> {
    try {
      const res = await this.fetcher(`${RELEASES}/download/latest.json`, { signal: AbortSignal.timeout(TIMEOUT_MS) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return ((await res.json()) as { version?: unknown }).version;
    } catch {
      // Release assets and the API have different network paths. Only accept a published updater release.
      const res = await this.fetcher("https://api.github.com/repos/OtterMind/duolo/releases/latest", {
        signal: AbortSignal.timeout(TIMEOUT_MS),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const release = (await res.json()) as { tag_name?: string; assets?: { name: string }[] };
      if (!release.assets?.some(asset => asset.name === "latest.json")) return null;
      return release.tag_name?.replace(/^v/, "");
    }
  }

  private async read(): Promise<string | null> {
    try {
      const version = await this.fetchVersion();
      if (typeof version !== "string" || !/^\d+\.\d+\.\d+$/.test(version)) throw new Error("no version in latest.json");
      this.version = version;
      this.retryAt = this.now() + FRESH_MS;
    } catch (err) {
      this.retryAt = this.now() + RETRY_MS;
      console.error(`[site] latest release: ${String(err)}`);
    }
    return this.version;
  }
}
