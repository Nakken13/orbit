# Security

## Boundaries

- **Hook pipe**: a named pipe restricted to the current Windows account, with one token per terminal and a check of the calling process. The bridge sends event names, identifiers and tool names; prompts, tool input, output and paths stay in the hook process.
- **Permissions**: Orbit never answers a Claude Code permission or question.
- **Terminal output** is untrusted: links open only with Ctrl+click and only for http and https; clipboard reads are refused.
- **Repositories** are untrusted: Git runs only when the configuration cannot start programs, or after the user agrees.
- **Network**: Orbit opens no listener and sends no data.

## Local data

`%APPDATA%\Orbit` holds workspaces and settings in clear text, including the commands you configure. Copies stay beside them: the last three saves (`*.bak1.json` to `*.bak3.json`), and files kept before an upgrade or a repair (`*.v1.json`, `*.corrupt-*.json`, `*.kept-*.json`), which Orbit never deletes. Terminal content, typed input and environment values are not saved. Do not put secrets in the arguments of a terminal.

## Reporting a problem

No private reporting channel has been chosen yet. Until then, open an issue that says only that you have a security report, without details.
