/**
 * Dossier shows US dates and 12-hour times everywhere ("4:30 PM", never 16:30),
 * whatever the Mac's region is set to. Every call that leaves the locale to the
 * system (undefined or []) gets en-US, and every call that doesn't pick an hour
 * cycle gets the 12-hour clock. This runs once, before the app renders, so it
 * also covers third-party components (charts, the editor) that format dates.
 */

const LOCALE = "en-US";

type Locales = string | string[] | undefined;

function withDefaults(locales: Locales, options?: Intl.DateTimeFormatOptions): [Locales, Intl.DateTimeFormatOptions] {
  const locale = locales === undefined || (Array.isArray(locales) && locales.length === 0) ? LOCALE : locales;
  const opts = { ...(options ?? {}) };
  if (opts.hour12 === undefined && opts.hourCycle === undefined) opts.hour12 = true;
  return [locale, opts];
}

/** "16:30" (stored form) → "4:30 PM". Returns the input when it isn't HH:MM. */
export function to12h(hhmm: string): string {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm.trim());
  if (!m) return hhmm;
  const h = Number(m[1]);
  return `${h % 12 === 0 ? 12 : h % 12}:${m[2]} ${h < 12 ? "AM" : "PM"}`;
}

export function installUsLocale() {
  const NativeDTF = Intl.DateTimeFormat;
  if ((NativeDTF as unknown as { __dossierUs?: boolean }).__dossierUs) return;

  const Patched = function (this: unknown, locales?: Locales, options?: Intl.DateTimeFormatOptions) {
    return new NativeDTF(...withDefaults(locales, options));
  } as unknown as typeof Intl.DateTimeFormat & { __dossierUs?: boolean };
  Object.defineProperty(Patched, "prototype", { value: NativeDTF.prototype });
  Object.defineProperty(Patched, "supportedLocalesOf", { value: NativeDTF.supportedLocalesOf.bind(NativeDTF) });
  Object.defineProperty(Patched, "__dossierUs", { value: true });
  Intl.DateTimeFormat = Patched;

  const proto = Date.prototype;
  const time = proto.toLocaleTimeString;
  const both = proto.toLocaleString;
  const date = proto.toLocaleDateString;
  proto.toLocaleTimeString = function (locales?: Locales, options?: Intl.DateTimeFormatOptions) {
    return time.call(this, ...withDefaults(locales, options));
  };
  proto.toLocaleString = function (locales?: Locales, options?: Intl.DateTimeFormatOptions) {
    return both.call(this, ...withDefaults(locales, options));
  };
  proto.toLocaleDateString = function (locales?: Locales, options?: Intl.DateTimeFormatOptions) {
    return date.call(this, ...withDefaults(locales, options));
  };
}
