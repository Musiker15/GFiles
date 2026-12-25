const WORDS = {
  en: { words: (count) => `${count} words`, copied: (count) => `${count} names copied` },
  de: { words: (count) => `${count} Wörter`, copied: (count) => `${count} Namen kopiert` },
};

export const say = (what, count) => (WORDS[gfiles.language] ?? WORDS.en)[what](count);
