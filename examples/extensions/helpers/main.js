import { say } from "./words.js";

export const commands = {
  count({ items }) {
    let words = 0;
    items.forEach((item, at) => {
      gfiles.progress(at, items.length);
      words += gfiles.readText(item.path).split(/\s+/).filter(Boolean).length;
    });
    return say("words", words);
  },

  names({ items }) {
    gfiles.copyText(items.map((item) => `- ${item.name}`).join("\r\n"));
    return say("copied", items.length);
  },

  note({ folder }) {
    const now = new Date();
    const two = (number) => String(number).padStart(2, "0");
    const day = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
    // A file that is there already isn't written over: this throws, and GFiles says why.
    gfiles.write(`${folder}\\${day}.md`, `# ${day}\r\n\r\n`);
    return `${day}.md`;
  },
};
