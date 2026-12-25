const TIMES = /^(\d+:)?\d+:\d+[.,]\d+ +--> /;

// What is written there is shown as it is, and not as Markdown.
const plain = (text) =>
  text
    .replace(/<[^>]*>/g, "")
    .replace(/[\\`*_{}[\]()#+\-.!|<>~&]/g, "\\$&")
    .trim();

export const previews = {
  subtitles({ item }) {
    const rows = [];
    for (const block of gfiles.readText(item.path).split(/\r?\n(?:\r?\n)+/)) {
      const lines = block.split(/\r?\n/);
      const at = lines.findIndex((line) => TIMES.test(line));
      if (at < 0) continue;
      const begins = lines[at].split(" ")[0].replace(/[.,]\d+$/, "");
      rows.push(`| ${begins} | ${lines.slice(at + 1).map(plain).filter(Boolean).join(" ")} |`);
    }
    // Nothing to show as a table: as it is.
    if (!rows.length) return { text: gfiles.readText(item.path) };
    const heads = gfiles.language === "de" ? ["Zeit", "Text"] : ["Time", "Text"];
    return { markdown: [`| ${heads.join(" | ")} |`, "| :-- | :-- |", ...rows].join("\n") };
  },
};
