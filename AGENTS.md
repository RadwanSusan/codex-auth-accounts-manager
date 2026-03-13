# Project Guidance

## Design Context

### Users
This product is for a solo technical power user managing multiple Codex and ChatGPT accounts from one desktop control surface. They use it while actively coding and troubleshooting, and they need to understand account state, launch targets, auth context, and rate-limit availability quickly enough to keep work moving without guesswork or interruption.

### Brand Personality
The interface should feel technical, trustworthy, and controlled. Its tone should project calm operational confidence rather than novelty, playfulness, or aggressive hacker theatrics. The product should feel dependable under pressure, with visual choices that support precision and clarity first.

### Aesthetic Direction
Keep the product dark-first, high-contrast, and premium in finish while preserving the utility of an operations console. Favor warm amber accents, disciplined hierarchy, strong legibility, dense but readable layouts, and restrained motion. The target feel is a polished desktop control room for serious technical work, not a generic SaaS dashboard, not a neon cyberpunk terminal, and not a playful consumer app.

Accessibility should remain a best-effort default: visible focus states, readable contrast, keyboard-friendly flows, and reduced-motion awareness should be built in where practical, without presenting formal WCAG compliance claims unless they are explicitly validated later.

### Design Principles
1. Optimize for operational clarity before decoration.
2. Make account state, limits, and launchability feel trustworthy at a glance.
3. Keep the visual language premium and restrained, not theatrical.
4. Use motion sparingly and only when it reinforces status or transitions.
5. Preserve high-density utility without collapsing into clutter.

## Testing Workflow

### Fast Verification
Run these first after any frontend or shell changes:

```bash
bun run typecheck
bun run build
/mnt/c/Users/danal/.cargo/bin/cargo.exe check --manifest-path src-tauri/Cargo.toml
```

These verify TypeScript, the Vite production build, and the Rust/Tauri compile path.

### Desktop Packaging
Use this to verify the real desktop bundle path:

```bash
bun run tauri:build
```

Expected result:
- the release `.exe` is produced
- Windows bundle artifacts are produced under `src-tauri/target/release/bundle/`
- current known successful outputs:
  - `msi/Codex Multi-Profile Manager_0.1.0_x64_en-US.msi`
  - `nsis/Codex Multi-Profile Manager_0.1.0_x64-setup.exe`

Important:
- The Windows bundler needs an `.ico` icon declared in `src-tauri/tauri.conf.json`
- current config relies on:
  - `bundle.icon = ["icons/icon.ico"]`

### Browser Smoke Suite
There is a browser-based smoke suite for the desktop shell:

```bash
bun run test:smoke
```

Files:
- `playwright.config.ts`
- `tests/smoke/app.spec.ts`
- `src/lib/mock-api.ts`

Behavior:
- The smoke suite runs the app through Vite on `127.0.0.1:4174`
- It does **not** require the real Tauri backend
- `src/lib/api.ts` falls back to `mockInvoke(...)` when `window.__TAURI_INTERNALS__.invoke` is unavailable
- Playwright is configured to use an installed Chromium binary from `%LOCALAPPDATA%\\ms-playwright` if present

Current smoke coverage:
1. Desktop shell loads and shows the primary workspace content
2. Runtime switching works and updates the runtime overview
3. Profile selection works and `More details` / `Advanced` disclosures open

### Manual Smoke Pass
After automated checks pass, validate these manually in the running desktop app:
- runtime rail switching
- profile selection in the panel
- create profile
- refresh limits
- refresh auth
- set default profile
- import existing homes
- detect WSL distros
- start Windows CLI / WSL CLI / Desktop app
- sync homes
- hot-swap / force relaunch flows

### Dev Runtime Notes
- `bun run tauri:dev` can fail if a stale Vite dev server is already using port `1420`
- `cargo run` can fail with Windows file-lock errors if a previous debug app instance is still running
- if that happens, check for:
  - a running `node` process serving Vite for this repo
  - a running `codex-auth-accounts-manager.exe` process from `src-tauri/target/debug/`

### Testing Principle
Prefer this order:
1. `typecheck`
2. `build`
3. `cargo check`
4. `tauri:build`
5. `test:smoke`
6. manual desktop smoke pass

This keeps failures easy to localize: static/frontend, Rust/Tauri compile, packaging, mocked UI flow, then live desktop behavior.
