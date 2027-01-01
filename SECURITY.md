# Security

## Boundaries

- **Hook pipe**: a named pipe restricted to the current Windows account, with one token per terminal and a check of the calling process. The bridge sends the name, time and cause of an event, identifiers, the name of the tool, the names of the model and of its effort level, and the number of background agents. Prompts, tool input, output and paths stay in the hook process.
- **Permissions**: Orbit never answers a Claude Code permission or question.
- **Terminal output** is untrusted: links open only with Ctrl+click and only for http and https; clipboard reads are refused.
- **Copied objects** go to the clipboard as text that other programs can read, and come back untrusted: limited in size and number, checked, with new identities. Terminals are left out of a copy, because it would show their folders and commands.
- **Templates from files** are untrusted: limited in size and number, checked, with new identities, without conversations or environment. Every command is shown before the template can be added, nothing in the file is looked for on the disk or the network before it is added, and nothing starts by itself. Orbit does not judge whether a command is safe. Characters that cannot be seen are refused in a command and removed from texts. An exported template holds program paths, arguments, first commands, notes and texts as they are written: read it before you share it.
- **Repositories** are untrusted: Git runs only when the configuration cannot start programs, or after the user agrees.
- **Network**: Orbit opens no listener and sends no data.

## Local data

`%APPDATA%\Orbit` holds workspaces and settings in clear text, including the commands you configure, and the last state and last use of each terminal. Copies stay beside them: the last three saves (`*.bak1.json` to `*.bak3.json`), and files kept before an upgrade or a repair (`*.v1.json`, `*.corrupt-*.json`, `*.kept-*.json`), which Orbit never deletes. What you write or paste in a note is saved in clear text too, also in the copies, and deleting the note does not remove it from them. Terminal content, input typed in a terminal and environment values are not saved. Do not put secrets in the arguments of a terminal.

## Reporting a problem

Use the [private form](https://github.com/Nakken13/orbit/security/advisories/new) on GitHub. It needs a GitHub account, and only you and the maintainers of this repository can read it. Do not open an issue: issues are public.

Give the commit you use, the version of Windows, the steps, and what somebody could do with the problem. Leave out real conversations, paths and secrets there too.

There is no release yet, so corrections go to `main`.
