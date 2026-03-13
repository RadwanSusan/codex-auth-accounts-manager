# Contributing

## Before You Start

- This project currently targets Windows + WSL workflows.
- Bun is the supported JavaScript package manager for local development.
- The app touches auth- and profile-related state, so test carefully and prefer disposable/local accounts while iterating on runtime integrations.

## Local Setup

1. Install Bun.
2. Install Rust stable and Cargo.
3. Install the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).
4. Install dependencies:

```bash
bun install
```

5. Install the Playwright browser used by the smoke suite:

```bash
bunx playwright install chromium
```

## Development Workflow

- Browser/mock mode:

```bash
bun run dev
```

- Tauri desktop mode:

```bash
bun run tauri:dev
```

- Typecheck:

```bash
bun run typecheck
```

- Smoke tests:

```bash
bun run test:smoke
```

The smoke tests use the mock API path, which makes them a good first check for UI and interaction changes.

## Coding Expectations

- Keep changes focused and avoid bundling unrelated cleanup into the same pull request.
- Preserve existing behavior unless the change explicitly intends to modify it.
- Update docs when setup, platform assumptions, or contributor workflow changes.
- Prefer adding or adjusting tests when you change user-visible behavior.

## Pull Requests

- Use a clear title and explain the user-facing impact.
- Include repro steps for bug fixes and screenshots/GIFs for UI changes when they help.
- Note any platform assumptions, especially if the change depends on Windows, WSL, or Tauri-specific behavior.
- Run `bun run typecheck` before opening the PR.
- Run `bun run test:smoke` when your change affects the UI flow covered by the smoke suite.

## Reporting Bugs And Ideas

- Open a GitHub issue with the environment, expected behavior, actual behavior, and steps to reproduce.
- If the issue involves auth/profile state, include sanitized logs or screenshots only. Do not post secrets, tokens, or private account data.
