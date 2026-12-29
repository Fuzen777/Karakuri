/** A piece of a file's name: a word or a version that can be made to stand for anything, or what is between two of them. */
export interface Part {
  text: string;
  word: boolean;
}

/** `App-1.2.0-x64.zip` is `App`, `1.2.0` and `x64`, then its extension, which always stays. */
export function splitName(name: string): Part[] {
  const extension = /\.[a-z0-9]+$/i.exec(name)?.[0] ?? "";
  const stem = name.slice(0, name.length - extension.length);
  const pieces = stem.match(/\d+(?:\.\d+)*[a-z]?(?![\p{L}\p{N}])|\p{L}+(?=\d+\.\d)|[\p{L}\p{N}]+|[^\p{L}\p{N}]+/giu) ?? [];
  return [...pieces.map((text) => ({ text, word: /[\p{L}\p{N}]/u.test(text) })), ...(extension ? [{ text: extension, word: false }] : [])];
}

/** The pattern for a name whose `changing` parts differ between versions. */
export function buildPattern(parts: readonly Part[], changing: ReadonlySet<number>): string {
  return parts.map((part, index) => (changing.has(index) ? "*" : part.text)).join("");
}

/** The parts a pattern leaves open in this name, or `null` when clicking parts couldn't give this pattern. */
export function changingParts(parts: readonly Part[], pattern: string): Set<number> | null {
  const wanted = pattern.toLowerCase();
  const search = (index: number, rest: string): number[] | null => {
    if (index === parts.length) return rest === "" ? [] : null;
    const { text, word } = parts[index];
    if (word && rest.startsWith("*")) {
      const found = search(index + 1, rest.slice(1));
      if (found) return [index, ...found];
    }
    return rest.startsWith(text.toLowerCase()) ? search(index + 1, rest.slice(text.length)) : null;
  };
  const found = search(0, wanted);
  return found && new Set(found);
}
