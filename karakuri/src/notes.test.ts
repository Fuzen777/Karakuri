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

  it("hides separators and headings without text around a heading", () => {
    const { intro, groups } = convert("Hello.\n\n##\n---\n## New\n- one\n\n---\n\n## ##\n***\n## Fixed\n---\n- two\n\n<h2></h2>\n<hr>\n\n## Misc\n\n___\n\n- three");
    expect(intro).toEqual(["Hello."]);
    expect(groups.map((group) => [group.title, group.items.map((item) => item.body)])).toEqual([["Features", ["one"]], ["Fixed", ["two"]], ["Misc", ["three"]]]);
  });

  it("reads an underlined line as a heading", () => {
    const { intro, groups } = convert("Version 2.0\n===\nHello.\n\nAdded\n-----\n- one\n\nother things\n---\n- two");
    expect(intro).toEqual(["Hello."]);
    expect(groups.map((group) => [group.kind, group.title, group.items.length])).toEqual([["feature", "Features", 1], ["known", "Other Things", 1]]);
  });

  it("keeps text that only has a separator under it", () => {
    const { intro, groups } = convert("Thanks for waiting!\n---\n## Fixed\n- one\n- two\n---\n\nSee you soon\n---\n");
    expect(intro).toEqual(["Thanks for waiting!"]);
    expect(groups.map((group) => group.items.map((item) => item.body))).toEqual([["one", "two", "See you soon"]]);
  });

  it("copes with empty notes", () => {
    expect(convert("")).toMatchObject({ intro: [], groups: [] });
  });
});
