# Progress

State on 2026-12-23. All milestones have an implementation; TASKS.md lists what remains.

- **Automated checks passing**: 74 unit, 9 interface, 13 terminal and 3 hook tests; format; clippy.
- **Checked on the release executable**: opens, blocks a second instance, idles, closes cleanly.
- **Checked with the real Claude Code 2.1.356**: interface renders, multi-line draft, resize, start and
  end hooks received. No prompt was sent, so real permissions and questions were not exercised; those
  states were tested with a simulated Claude through the real hook bridge.
- **Screens reviewed**: 1366x768, 1920x1080 and 2560x1440, at 100, 125 and 150%.
