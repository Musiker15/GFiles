# Extensions

An extension adds commands to the menus, or shows a kind of file in the preview. It is a small folder with a description and JavaScript. Anyone can write one, and GFiles needs no change for it.

## Install one

**Extensions…** is in the command palette (`Ctrl+Shift+P`) and in **Settings → Advanced → Extensions**. An extension comes from

- the address of a public repository on GitHub, such as `https://github.com/owner/repository`. The address of a branch, a tag or a folder in it works too, as the browser shows it: `https://github.com/owner/repository/tree/main/folder`. A branch with a `/` in its name can't be given this way,
- a folder on your PC, or
- a zip file.

GFiles copies it, reads what it wants and shows you that. Nothing of it runs, and nothing is installed, before you press **Install**.

The list has a box that turns an extension off, and buttons to remove it and, for one from GitHub, to look for a newer version. GFiles never updates an extension by itself. When a newer version wants more than the one you have, the question marks what is new.

Its commands are in the menu of files or folders under **Extensions**, in the menu of the empty space, and in the command palette. A preview takes the place of the usual one. The usual one is a click away under **Built in**.

## What one can do

An extension's JavaScript runs in a process of its own and has no way to your files or the internet. All it can do is ask GFiles, and GFiles answers only what you agreed to:

| Right | What it allows |
| :--- | :--- |
| none | To see the names, places and sizes of what you select, and which folder you are in, when you run a command |
| `"read": "selection"` | To read what you select, with everything in selected folders |
| `"read": "folder"` | To read everything in the folder shown and below it |
| `"write": true` | To make new files and folders in the folder shown, and to rename what you select. It can't change or delete a file |
| `"hosts": ["api.example.com"]` | To talk to these servers over `https`, and to no other, and to send them what it sees or reads. Ten at most |
| `"clipboard": true` | To put text on the clipboard. It can't read what is there |

A preview gets the one file that is shown and nothing else, whatever the extension may do as a command. It has no way to a server. When you click a link in what it shows, GFiles shows you the whole address first, as an extension could write there what it read.

More about the limits:

- A link in a folder that leads out of it isn't followed.
- Files made by an extension that talks to servers get Windows' mark for files from the internet, so that Windows warns before it runs one.
- A command can be stopped in its notice. A preview is ended after 10 seconds. Both are ended when they take more than 512 MB of memory.
- When the files of an installed extension change and want more than you agreed to, or show more kinds of files, it is off until you install it again.

Nobody checks extensions, and there is no shop for them. The limits hold for a bad one too, but an extension that may read your files and talk to a server can send them there. Install such a one only if you trust who made it.

Each [profile](profiles.md) has its own extensions. They are in the folder `extensions` of its data.

## Write one

[Small helpers](../examples/extensions/helpers) has three commands, and [Subtitles](../examples/extensions/subtitles) has a preview. Both can be installed from their folders. After a change, add the folder again.

### `extension.json`

```json
{
  "id": "word-count",
  "name": { "en": "Word count", "de": "Wörter zählen" },
  "version": "1.0.0",
  "description": "Counts the words of text files",
  "author": "Your name",
  "main": "main.js",
  "rights": { "read": "selection" },
  "commands": [
    { "id": "count", "title": "Count words", "on": "files", "endings": ["txt", "md"], "most": 100 }
  ],
  "previews": [{ "id": "words", "endings": ["words"] }]
}
```

| Field | |
| :--- | :--- |
| `id` | Small letters, digits and `-`. An extension with the id of another takes its place |
| `name`, `version` | Needed. `name`, `description` and the `title` of a command are a text, or one for each language with `en` among them |
| `main` | The script it begins with. `main.js` when it isn't said |
| `rights` | As above. A right GFiles doesn't know is an error, so nothing goes unsaid |
| `commands` | `on` is `files`, `folders`, `any` or `background` (the folder shown, with nothing selected). `endings` and `most` say which and how many it takes |
| `previews` | The endings of the files it shows |

It may have up to 1,000 files and 32 MB.

### The script

`main.js` is a JavaScript module and can import others of the extension with `./`. It exports a function for each command and each preview, under their ids:

```js
export const commands = {
  count({ items, folder }) {
    const words = items.map((item) => gfiles.readText(item.path).split(/\s+/).filter(Boolean).length);
    return `${words.reduce((a, b) => a + b, 0)} words`;
  },
};

export const previews = {
  words({ item }) {
    return { markdown: `# ${item.name}\n\n${gfiles.readText(item.path)}` };
  },
};
```

An item has a `path`, a `name`, an `ending` in small letters, a `size`, and `folder`, which says whether it is one. `folder` beside `items` is the folder shown, or `null` where there is none, as in search results.

A command returns the text of its notice, or nothing. A preview returns `{ markdown }`, or `{ text, language }` for text with colors. Up to 1 MB of either is shown. Pictures in Markdown can be `data:` addresses, and those on the internet aren't loaded. Both functions can be `async`. What a function throws is shown.

| | |
| :--- | :--- |
| `gfiles.read(path)` | The bytes of a file as a `Uint8Array`. Throws for more than 64 MB. `gfiles.read(path, { most })` for its beginning |
| `gfiles.readText(path)` | A file as text, from UTF-8 |
| `gfiles.list(path)` | What is in a folder, as items |
| `gfiles.write(path, what)` | Makes a file of a text or bytes. Throws when there is one |
| `gfiles.makeFolder(path)` | Makes a folder |
| `gfiles.rename(path, name)` | Gives a selected item, or one it made, another name. Returns its new path |
| `gfiles.fetch(url, { method, headers, body })` | Asks a server. Has `status`, `ok`, `headers`, `bytes`, `text()` and `json()` |
| `gfiles.copyText(text)` | Puts text on the clipboard when the command is done |
| `gfiles.progress(done, total)` | How far it is, for the notice |
| `gfiles.asset(name)` | The bytes of a file of the extension |
| `gfiles.encode`, `gfiles.decode`, `gfiles.base64` | Text to bytes, bytes to text, bytes to Base64 |
| `gfiles.language` | The language of the window, such as `en` or `de` |
| `console.log` | Writes a line to the log. **Copy what the last one wrote down** in the dialog has it |

These answer at once and need no `await`. The engine is [QuickJS](https://github.com/quickjs-ng/quickjs), with the language of today's browsers but nothing of a page: no `document`, `setTimeout` or `require`.
