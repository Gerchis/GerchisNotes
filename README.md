<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" alt="">
</p>

# Gerchis' Notes

A small Windows desktop app for daily notes and tasks. It is a narrow window that stays on top of the others, with a calendar and, below it, the tasks and the note of the day you pick.

- **One Markdown note per day**, in plain `.md` files you can share with Obsidian.
- **A task list per day**, with subtasks, repeating tasks, times, timers, priorities and categories.
- **Local.** No account and no cloud: your data stays in files on your computer.
- **Private on calls.** By default the window doesn't appear in screenshots or when you share your screen.
- **Scriptable**, if you want it: command line tool, HTTP API, hooks and an MCP server for AI agents. The API and the MCP server are off by default.

The interface is in English and Spanish, and you can [add more languages](#languages).

## Contents

- [Install](#install)
- [First steps](#first-steps)
- [Features](#features)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Configuration](#configuration)
- [Customization](#customization)
- [Automation](#automation)
- [Your data and privacy](#your-data-and-privacy)
- [Development](#development)
- [More documentation](#more-documentation)
- [License](#license)

## Install

Download `GerchisNotes_x.y.z_x64-setup.exe` from the [Releases](../../releases) page and run it. If there is no release yet, [build it from source](#development).

- The installer isn't signed, so Windows SmartScreen may show a warning.
- The `-setup.exe` installer also adds the `gnotes` command to your `PATH`. The `.msi` doesn't.

## First steps

1. Open the app. Today is already selected.
2. Type in **Add a task…** and press Enter.
3. Write in the note, in Markdown. It saves itself.
4. **Right-click** anywhere for the options: theme, language, orientation and more. Right-clicking a task or a calendar day adds options of its own.
5. Closing the window only hides it in the system tray. To quit, right-click the tray icon → **Quit**.

Press `Ctrl+Alt+N` from any program to show or hide the window.

## Features

### Calendar

- A dot marks a day with pending tasks, a line one with a note, and a diamond one with repeating tasks planned.
- Right-click another day → **Import unfinished tasks** to bring its pending tasks to the selected day.
- Right-click the clock for 12 or 24-hour time, or the grid to choose the first day of the week.

### Tasks

- **Edit** a task by clicking its text. Enter saves and Esc cancels.
- **In progress:** right-click the checkbox.
- **Reorder** by dragging the ⠿ handle. Drop a task on another one to make it a subtask, or right-click → **New subtask**.
- **Repeat:** right-click → **Repeat** → every day, week or month. Future days show what is planned, and each task is created when its day arrives. Days when the app wasn't running are not filled in.
- A day can't have two tasks with the same text.

### Task tags

Write these anywhere in a task's text, separated by spaces, and the app shows them as tags. For example: `Client meeting [15:00-16:00] [!] #work https://meet.google.com/abc`

| You write | What it is |
|---|---|
| `[15:00]` | Due time. Highlighted from 15 minutes before |
| `[15:00-16:00]` | Time span, better for meetings. Highlighted while it lasts |
| `[15:00!]`, `[15:00 !10m]` | Time with a Windows notification, on time or 10 minutes before |
| `[30m]`, `[2h]`, `[1h30m]` | Countdown. Click it to start or pause |
| `[30m!]` | Countdown with a Windows notification at zero |
| `[>]` | Stopwatch |
| `[!]`, `[!!]` | High priority, urgent |
| `#work` | Category. Click it to filter the list |
| `[@Ana]` | Person. Click it to filter the list |
| `https://…` | Link, shortened to its domain |

- Times are always written in 24-hour format.
- Only one timer runs at a time, and it keeps counting with the app closed. The time spent is saved in the tag, as in `[30m>12m3s]`.
- Notifications need the app to be running, even if it is hidden in the tray.

### Notes

- Markdown with live preview: you only see the syntax on the line you are editing.
- `Ctrl+click` opens a link.
- You can edit the same file in another program. Changes are picked up when you return to the window, and if both sides changed, the app asks which version to keep.
- `- [ ]` checkboxes inside a note are separate from the task list.

### Window

- **Orientation:** vertical, or horizontal with three columns.
- **Collapse** the calendar, the tasks or the note by clicking its title.
- **Share the space** between tasks and note by dragging the handle between them.
- **Always on top** and **Hide when sharing screen** are both on by default. Turn them off in the right-click menu, for example to take a screenshot of the app.
- With **Hide when sharing screen** on, notifications don't show the task's text.

## Keyboard shortcuts

| Shortcut | Works | Action | Setting |
|---|---|---|---|
| `Ctrl+Alt+N` | Anywhere | Show or hide the window | `show_hide` |
| `Ctrl+Alt+T` | Anywhere | Add a task to today | `quick_task` |
| `Ctrl+Alt+J` | Anywhere | Write in today's note | `quick_note` |
| `Alt+Home` | In the window | Go to today | `go_today` |
| `Alt+Left` / `Alt+Right` | In the window | Previous / next day | `prev_day` / `next_day` |
| `Ctrl+1` | In the window | Cursor in "Add a task…" | `focus_tasks` |
| `Ctrl+2` | In the window | Cursor at the end of the note | `focus_note` |
| `Ctrl+S` | In the note | Save now | – |

You can change the ones with a setting in `config.ini`, or turn them off with `none`. The calendar, the task handles and the divider also work with the arrow keys.

## Configuration

Right-click → **Open configuration folder** and edit `config.ini`. Every setting is explained in the file. An empty value uses the default, and changes apply when you restart the app (tray → **Quit**, then open it again).

```ini
[folders]
notes = D:\Obsidian\Vault\Daily

[notes]
name = YYYY/MM/YYYY-MM-DD

[shortcuts]
show_hide = Ctrl+Alt+H
quick_note = none
```

**Using it with Obsidian.** Set `notes` to your daily notes folder and `name` to the date format you use in Obsidian. The codes are the same (`YYYY`, `YY`, `MM`, `M`, `DD`, `D`), but month and weekday names (`MMMM`, `dddd`) aren't supported. Changing the format doesn't rename existing notes.

## Customization

Changes to these files show up as soon as you save them.

### Languages

Each file in `config/lang` is a language. To add one, copy `en.json` with the new language code (`fr.json`, `pt-BR.json`) and translate its texts. It appears in the **Language** menu, and missing texts are shown in English.

### Styles and palettes

The app comes with light and dark themes, 6 styles and 9 color palettes. They all live in `config/styles/style.css`, where you can edit them, remove them or add your own:

```css
:root[data-palette="coral"] {
  --name: "Coral";
  --accent: light-dark(oklch(0.58 0.15 30), oklch(0.8 0.11 30));
}
```

The file lists the available variables and includes a complete example.

## Automation

All of this talks to the running app, so changes appear in the window at once. The full reference is in [docs/api.md](docs/api.md) (in Spanish).

### Command line and HTTP API

Turn the API on in `config.ini` and restart the app:

```ini
[api]
enabled = true
```

Then, in a new console:

```sh
gnotes task add "Send the invoice [17:00!] #work"
gnotes task list
gnotes note append "Called the client"
gnotes open tomorrow --focus tasks
gnotes help
```

Add `--json` to any command to use it from scripts.

The same operations are available over HTTP at `http://127.0.0.1:47615/v1`, plus a live stream of events (`/v1/events`). With the app running, open <http://127.0.0.1:47615/docs> for the interactive documentation. The API only accepts connections from your computer, and requests need the token stored in `config/api/token`.

### AI agents (MCP)

An agent such as Claude Code or Claude Desktop can read and manage your notes and tasks. Turn it on in `config.ini` and restart the app:

```ini
[mcp]
enabled = true
access = write
```

| `access` | The agent can |
|---|---|
| `read` | Only read |
| `write` (default) | Also add to notes, and create and change tasks |
| `full` | Also replace notes and delete tasks |

Then connect the agent. In Claude Code:

```sh
claude mcp add gnotes -- gnotes mcp
```

In Claude Desktop and other clients:

```json
{ "mcpServers": { "gnotes": { "command": "gnotes", "args": ["mcp"] } } }
```

> [!WARNING]
> What the agent reads is sent to its model's provider, unless the model runs on your computer.

### Hooks

The app can run a program or call a local URL when something happens: a task is completed, a note is saved, a new day starts… They are set in `config/hooks/hooks.json`:

```json
{
  "hooks": [
    { "on": "task.completed", "command": "powershell -NoProfile -File C:\\scripts\\done.ps1" },
    { "on": "day.started", "webhook": "http://localhost:5678/webhook/new-day" }
  ]
}
```

- A command gets the event as JSON on stdin.
- Webhooks can only point to your own computer.
- The special `note.template` hook provides the starting text of new notes.
- Failures are written to `hooks.log`, in the same folder.

## Your data and privacy

| What | Default location |
|---|---|
| Notes (`YYYY-MM-DD.md`) | `Documents\GerchisNotes` |
| Tasks (`tareas.db`, SQLite) | `%APPDATA%\local.notasdiarias.app` |
| Window and language preferences (`window.json`) | `%APPDATA%\local.notasdiarias.app` |
| Settings, languages, styles, hooks and API tokens | `%APPDATA%\local.notasdiarias.app\config` |

To back up your data, quit the app and copy the notes folder and `%APPDATA%\local.notasdiarias.app`. Notes and tasks are stored unencrypted.

Data only leaves your computer if you set that up yourself: by connecting an AI agent, writing a hook that sends it, or keeping the folders in a synced location.

## Development

Built with [Tauri 2](https://tauri.app), Rust, React 19 and TypeScript.

You need Windows, Node 26 or later, [pnpm](https://pnpm.io), [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```sh
pnpm install
pnpm tauri dev      # run in development
pnpm tauri build    # installers, in src-tauri/target/release/bundle
```

Tests:

```sh
pnpm test                     # frontend
cd src-tauri && cargo test    # backend
```

| Folder | Contents |
|---|---|
| `src/` | Interface (React) |
| `src-tauri/src/` | App logic, API and hooks (Rust) |
| `src-tauri/src/bin/gnotes/` | Command line tool and MCP server |
| `src-tauri/templates/` | Default configuration, languages and styles |
| `tests/` | Frontend tests |

## More documentation

These documents are in Spanish:

- [User manual](docs/manual.es.md): every feature in detail
- [API, command line, MCP and hooks](docs/api.md)
- [Task tags](docs/etiquetas.md)
- [Architecture and decisions](docs/arquitectura.md)
- [Product](PRODUCT.md) and [design](DESIGN.md)

## License

[MIT](LICENSE). The bundled [Scalar](https://github.com/scalar/scalar) API viewer has its own [license](src-tauri/assets/scalar/LICENSE).
