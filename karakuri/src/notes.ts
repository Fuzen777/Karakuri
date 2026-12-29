import { parseReleaseBody, type ChangelogGroup, type ChangelogRelease } from "@fuzen/ui/core";
import type { ReleaseNotes } from "./types";

const MINOR_WORDS = new Set(["a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "with", "as", "at", "by", "from"]);

/** Only fully lowercase headings are re-cased: anything else was written that way on purpose. */
function titleCase(heading: string): string {
  if (heading !== heading.toLowerCase()) return heading;
  const words = heading.split(" ");
  return words
    .map((word, index) => (index > 0 && index < words.length - 1 && MINOR_WORDS.has(word) ? word : word.charAt(0).toUpperCase() + word.slice(1)))
    .join(" ");
}

function plain(text: string): string {
  return text
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/[*_`]/g, "")
    .replace(/:$/, "")
    .trim();
}

/** Leaves the Markdown that the notes layout can show, and nothing else. */
function tidy(body: string): string {
  return body
    .replace(/\r\n?/g, "\n")
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<h([1-6])[^>]*>([\s\S]*?)<\/h\1>/gi, "\n## $2\n")
    .replace(/<li[^>]*>/gi, "\n- ")
    .replace(/<\/?[a-z][^<>]*>/gi, "")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/(^|[\s(])https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/(?:pull|issues)\/(\d+)/g, (address, before: string, number: string) => `${before}[#${number}](${address.trim().replace(/^\(/, "")})`);
}

interface Section {
  title: string | null;
  items: string[];
  /** The title as written, when it was underlined with dashes: they may only have been a separator under some text. */
  guessedFrom?: string;
}

const VERSION_TITLE = /^\W*(version|release|v)?\s*v?\d+(\.\d+)*[a-z]?(\s|$)/i;

function split(body: string): Section[] {
  const sections: Section[] = [{ title: null, items: [] }];
  // A blank line ends a paragraph, but not a list item.
  let joins = false;
  // The line above is a paragraph of its own, so an underline makes it a title.
  let canBeTitle = false;
  let inCode = false;
  for (const line of tidy(body).split("\n")) {
    const text = line.trim();
    const section = sections[sections.length - 1];
    const couldBeTitle = canBeTitle;
    canBeTitle = false;
    if (/^(```|~~~)/.test(text)) {
      inCode = !inCode;
      joins = false;
      continue;
    }
    if (inCode) {
      if (text) section.items.push(`\`${text.replace(/`/g, "")}\``);
      continue;
    }
    const heading = /^#{1,6}\s+(.+?)\s*#*$/.exec(text)?.[1] ?? /^(?:\*\*|__)([^*_]+)(?:\*\*|__):?$/.exec(text)?.[1];
    const item = /^(?:[-*+]|\d+[.)])\s+(.+)$/.exec(text)?.[1];
    if (couldBeTitle && /^(-{2,}|={2,})$/.test(text)) {
      const written = section.items.pop()!;
      sections.push({ title: titleCase(plain(written)), items: [], guessedFrom: text.startsWith("-") ? written : undefined });
      joins = false;
    } else if (!text || /^([-*_=]\s*){3,}$/.test(text) || /^#{1,6}(\s+#+)?$/.test(text)) {
      joins = false;
    } else if (heading) {
      sections.push({ title: titleCase(plain(heading)), items: [] });
      joins = false;
    } else if (/^\W*full changelog\W/i.test(text)) {
      joins = false;
    } else if (item) {
      section.items.push(item.replace(/^\[[ x]\]\s+/i, ""));
      joins = true;
    } else if (joins) {
      section.items[section.items.length - 1] += ` ${text}`;
    } else {
      section.items.push(text.replace(/^>\s*/, ""));
      joins = true;
      // A sentence above dashes is only followed by a separator.
      canBeTitle = text.length <= 60 && !/^>|[.!?,;]$/.test(text);
    }
  }
  return sections;
}

/**
 * Turns notes written in any style into the What's New layout. Each section is parsed by itself, because the shared
 * parser gathers every heading it doesn't know into a single one.
 */
export function convertNotes({ tag, date, body }: ReleaseNotes): ChangelogRelease {
  const intro: string[] = [];
  const groups: ChangelogGroup[] = [];
  for (const { title, items, guessedFrom } of split(body)) {
    if (items.length === 0) {
      // Nothing was under it, so it was a line of text after all.
      if (guessedFrom && title && !VERSION_TITLE.test(title)) {
        const last = groups[groups.length - 1];
        if (last) last.items.push({ label: null, body: guessedFrom });
        else intro.push(guessedFrom);
      }
      continue;
    }
    // Notes often open with the version itself, which is already shown above them.
    if (title === null || VERSION_TITLE.test(title)) {
      intro.push(...items);
      continue;
    }
    const parsed = parseReleaseBody(`### ${title}\n\n${items.map((item) => `- ${item}`).join("\n")}`).groups[0];
    if (parsed) groups.push({ ...parsed, title: parsed.kind === "known" ? title : parsed.title });
  }
  return { version: tag.replace(/^v(?=\d)/i, ""), date: date?.slice(0, 10) ?? null, notice: null, intro, groups };
}
