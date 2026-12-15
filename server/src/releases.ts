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
  private checkedAt = 0;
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
    const version = await this.latest();
    return version ? `${REPO}/releases/download/v${version}/${file.replace("{v}", version)}` : RELEASES;
  }

  private stale() {
    const age = this.now() - this.checkedAt;
    return this.checkedAt === 0 || age > (this.version ? FRESH_MS : RETRY_MS);
  }

  private async read(): Promise<string | null> {
    try {
      const res = await this.fetcher(`${RELEASES}/download/latest.json`, { signal: AbortSignal.timeout(TIMEOUT_MS) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const { version } = (await res.json()) as { version?: unknown };
      if (typeof version !== "string" || !/^\d+\.\d+\.\d+$/.test(version)) throw new Error("no version in latest.json");
      this.version = version;
    } catch (err) {
      console.error(`[site] latest release: ${String(err)}`);
    }
    this.checkedAt = this.now();
    return this.version;
  }
}
