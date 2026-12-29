import { describe, expect, it } from "vitest";
import { convertNotes } from "./notes";

const convert = (body: string, tag = "v2.0") => convertNotes({ tag, date: "2026-12-23T18:00:00Z", body });

describe("convertNotes", () => {
  it("keeps every heading it doesn't know apart", () => {
    const { groups, version, date } = convert("## duplicates\n* one\n* two\n\n## misc\n* three");
    expect(version).toBe("2.0");
    expect(date).toBe("2026-12-23");
    expect(groups.map((group) => [group.title, group.items.length])).toEqual([["Duplicates", 2], ["Misc", 1]]);
  });

  it("recognizes the usual headings at any level", () => {
    const { groups } = convert("# Bug Fixes\r\n- a\r\n#### Added\r\n- b\r\n**Breaking Changes**\r\n- c");
    expect(groups.map((group) => group.kind)).toEqual(["fix", "feature", "breaking"]);
  });

  it("puts plain text and the version's own heading in the introduction", () => {
    const { intro, groups } = convert("# Version 700\n\nSmall fixes only.\n\nThanks!");
    expect(groups).toEqual([]);
    expect(intro).toEqual(["Small fixes only.", "Thanks!"]);
  });

  it("joins wrapped lines and shortens GitHub addresses", () => {
    const { groups } = convert("## What's Changed\n* Fix a crash\n  on start by @a in https://github.com/x/y/pull/12\n\n**Full Changelog**: https://github.com/x/y/compare/v1...v2");
    expect(groups[0].items).toHaveLength(1);
    expect(groups[0].items[0].body).toBe("Fix a crash on start by @a in [#12](https://github.com/x/y/pull/12)");
  });

  it("drops HTML and pictures", () => {
    const { intro } = convert('<p align="center"><img src="a.png"></p>\n![shot](b.png)\nHello <b>there</b>');
    expect(intro.join(" ")).toBe("Hello there");
  });

  it("copes with empty notes", () => {
    expect(convert("")).toMatchObject({ intro: [], groups: [] });
  });
});
