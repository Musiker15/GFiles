# Threads

The UI thread draws and takes input, and never waits. Everything that can wait (a disk, a network share, a child process, Windows' shell) runs somewhere else and sends its answer back. This page says where, and what each thread is called in `panics.log` and in a debugger.

GFiles doesn't start all of them. `glint-shortcut`, `glint-jump-list`, `glint-background`, `marks-settle` and `connection-cost` belong to `glint-ui`, the window of Glint, which GFiles doesn't use.

## Where work runs

| Where | Its threads | What runs there |
|---|---|---|
| The UI thread | 1 | GPUI: every view and entity. |
| GPUI's background executor | GPUI's own | `cx.background_spawn`: a view's own work off the UI thread. |
| Core's runtime (`glint_core::host::async_runtime`) | 4 workers and tokio's blocking threads, all named `glint-core` | `glint-core`'s async calls, which the interface makes through `core_bridge::call`. |
| The two lanes (`glint_core::aware::pool`) | Two rayon pools: `glint-aware-quiet-N` (half the cores, 2 to 8) and `glint-aware-now-N` (every core, 2 to 12) | Probes. *Quiet* looks ahead, in Windows' efficiency mode and at background I/O priority. *Now* is what something on screen waits for. |
| Threads of their own | Named, listed below | A loop that lasts the whole run, or one job that blocks. |
| Scoped threads (`std::thread::scope`) | Unnamed | A fan-out inside one call, joined before it returns: the small files of a copy, the pages of a PDF, a folder's documents. |

**Back to the UI thread.** A GPUI task awaits core's answer (`async_runtime::spawn`, or `core_bridge::call` for a function that can fail). A stream arrives through a `Sink` and updates the view once a frame at most. Code that must run on the UI thread itself is posted with `core_bridge::post_to_ui`: a message (`WM_JOB`) to a message-only window.

## Rules

- **A thread has a name.** `glint_core::named_thread(name, work)` is `std::thread::spawn` with one. `thread::Builder` is for a caller that carries on when the thread can't start. Scoped threads have none.
- **Every panic is written to `panics.log`** with the thread's name (`glint_core::crash`). What happens next depends on where it was:
  - Core's runtime: the call fails with the reason, and GFiles carries on.
  - A job posted to the UI thread, or a tray callback: caught, and GFiles carries on.
  - A thumbnail worker: that job fails and the worker takes the next.
  - The queue's thread: its job fails, and those that waited for its drives start.
  - A search (`find`, and the threads that check what it found): the search stops and says it failed.
  - Any other thread of one job: the thread ends, and its job gives no answer.
- **A lock survives a panic.** Locks are taken with `lock().unwrap_or_else(PoisonError::into_inner)`, so one job's panic doesn't shut every later job out.
- **A message loop for other processes gets its own thread.** A hot key (`dialog-hotkey`, `glint-shortcut`), the window later launches look for (`glint-launch`) and the stand-in among the shell's windows (`glint-shell-window`) each pump messages on a thread of their own. So does what the shell shows (`glint-shell`): Windows' own menu beside GFiles', whose loop would stop the UI thread for as long as it is open, and Windows' Properties window, which may go on using the thread that asked for it.
- **COM is set up per thread.** The lanes' threads are in the multithreaded apartment (`com::mta`). A shell call that needs a single-threaded one gets a thread for it (`shell::in_sta`, named `shell-sta`). `glint-shell` has OLE besides (`com::ole`), as an app's command may copy or drag.
- **The UI thread doesn't ask the shell for something on a share before the share has answered.** When a server doesn't answer, the shell's call waits for most of a minute. `shell::reach` signs in and looks for the item first, off the UI thread, and says why when it can't.

## For the whole run

| Name | Started | Does |
|---|---|---|
| `glint-launch` | At start | Hears later launches and hands them to the running app. |
| `glint-persist` | At start | Writes the saved state when it changes. |
| `glint-preview-watchdog` | When the preview host is first used | Cancels a call into a preview handler that hangs. |
| `glint-previewer` | With the first preview by a handler, one for each handler | Starts the program the handler is in (Excel, for one), and keeps it running for the next files. It ends two minutes after the last of them. |
| `glint-shortcut` | When a global shortcut is set | The shortcut's hot key. |
| `glint-haptics` | At the first cue | Plays haptic cues. |
| `dialog-hotkey` | Once the first folder is shown, in every window's process | Ctrl+Alt+G and Ctrl+G: hears which window comes to the front (a WinEvent hook) and holds the keys while a file dialog is, when the window used last is this process's; a press puts the dialog in the folder it shows. In the main process it also hands each dialog box that comes to the front to `file-dialog`, when Glint's own dialogs are on. |
| `glint-shell` | When Windows' own menu is first opened beside GFiles', or Windows' Properties window | One job after another: reads the menu with what every app adds, shows it and runs what is chosen; opens the Properties window. While a command, an app's extension or a share holds it up, the next job starts another. |
| `model-draw-N` | At the first 3D model in the preview | One less than there are processors: they draw it (`fg-models`). |
| `thumbs-N` | A second after opening | 2 threads that look thumbnails up, and 2 to 8 that make them and read programs' own icons. |
| `thumbs-draw-N` | At the first EPS file without a picture in it, with stet installed | 1 to 4 threads that each wait for one stet, which draws the thumbnail in a process of its own. |
| `marks-ledger` | At the ledger's first use | Once a second, reads the ledger again if another process wrote it. |
| `queue` | With a copy or a move that is big or that you send to the queue | One job, then ends. It starts the jobs that waited for its drives. |
| `marks-settle` | 30 seconds after start, release builds only | Once after the update: old color tags become labels, on the quiet lane. |

## For one job

| Name | Does |
|---|---|
| `find` | One file search. |
| `cleanup-progress` | Forwards a Clean up scan's progress from `glint-core` to the dialog, and ends with the scan. |
| `cleanup-compare-N` | Compare the contents of files for Clean up's duplicates: one thread on a hard disk, else 2 to 8. They end with the scan. |
| `fd-stderr`, `tool-stdout`, `tool-stderr`, `doc-reader`, `difftastic-out`, `jq-values`, `jq-text`, `jq-stdin` | Read or feed a child process's pipes, so that none fills up and stalls it. |
| `reap` | Waits for a child that was killed, which can take a minute. |
| `drive-info` | One per drive letter, with 800 ms for all: a sleeping share doesn't hold the others up. A letter whose thread is still out isn't asked again; what it says goes to each list that didn't wait for it. |
| `smb-resolve`, `smb-probe`, `smb-learn` | A server's addresses, whether its ports answer, and its network card. The first two have a deadline. |
| `shell-sta`, `shell-dialogs` | A shell call in its own apartment, and its dialogs brought to the front. |
| `dialog-jump` | Puts a file dialog in a folder, off `dialog-hotkey` (a hung dialog mustn't keep the keys held). |
| `dialog-name` | Puts the typed name back into a file dialog after it moved. |
| `file-dialog`, `file-dialog-start`, `file-dialog-lines` | In the main process, one per dialog box that comes: waits for it to show that it is a file dialog, hides it and asks whether GFiles can answer it, while the second starts the process that stands in for it. Stays until that one ends, then shows the dialog again if it is still there. The third reads what the process standing in says on its standard output. |
| `file-dialog-heal` | In the main process, at start: shows the file dialogs that an earlier run left hidden. |
| `file-dialog-read`, `file-dialog-follow` | In a process that stands in for a file dialog: reads what the program asks and waits for the main process to hand the dialog over, before the window opens; then hears the dialog come to the front and go. |
| `gallery-dates`, `gallery-save` | Reads the dates of the gallery's pictures; saves its cache a moment after the last change. |
| `install-watch` | Cancels a tool's install that stalls. |
| `marks-open`, `marks-wake`, `marks-roots` | The ledger's first read; waiting marks given back to a folder's items; which of an import's roots can be reached. |
| `warm-folders`, `thumbs-warm-up` | At start: reads the last session's folders ahead, and starts the thumbnail workers. |
| `glint-background`, `glint-verbs`, `glint-archive-sweep` | Soon after start: removes what retired features, tool installs and old extractions left, and repairs the shell's entries (release builds only). |
| `glint-pdf`, `glint-player`, `glint-player-work` | One PDF preview; one player; its decoding. |
| `glint-shell-window` | The stand-in among the shell's windows, for as long as it is held. |
| `glint-follow`, `glint-main-watch` | A second window follows the main window's settings, and notices when the main process ends. |
| `glint-jump-list`, `glint-reveal` | Updates the Jump List; starts File Explorer with an item selected. |
| `database` | Two for each open window of a database: one reads its rows, and one counts them. They end with the window. |
| `connection-cost` | Asks Windows for the updater whether the internet connection is metered. |

## The index service

`glint-index` is a process of its own. A listener and a pool of `pipe-worker` threads serve its pipe. Each volume it indexes has two threads, `index C:` and `journal-watch-C`. One unnamed thread notices when the Microsoft Store package that installed the service is gone, and scans fan out on scoped threads. Windows asks on threads of its own whether a drive may be removed, in GFiles too. The answer waits there until the drive's files are closed (`glint-win/src/removal.rs`).

## Finding them

`rg "named_thread\(|thread::Builder|thread::scope|thread_name" crates` lists every start.
