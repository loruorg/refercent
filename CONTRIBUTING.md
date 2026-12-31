# Contribute to Refercent

For a bug report, include the commit ID, the steps to repeat the problem and the result you expected. Use the [private reporting process](SECURITY.md) for security issues.

## Run the checks

Use a Rust toolchain with the 2024 edition, rustfmt and Clippy. Install Node.js 24 and npm for the site.

Set `DATABASE_URL` to a local PostgreSQL test server. The SQLx tests create temporary databases. Use a role with permission to create databases. Keep test data separate from production.

From the repository root, run the Rust checks.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
```

Install the site dependencies from the lockfile. Run the checks in `web`.

```sh
cd web || exit 1
npm ci
npm run lint
npm run check
npm run build
npm test
```

From the repository root, run `./scripts/browser-test.sh` with Chromium installed by Playwright and port 8080 available. The script starts the test API and stops it after the browser tests.

For a running installation, run `node scripts/smoke.mjs SITE_ORIGIN API_ORIGIN`. Omit both arguments for the local Compose setup. The check reads the database status and verifies the browser sign-in policy without creating an account.

If you change the logo geometry, install the site dependencies first. Then run `node scripts/brand/build.mjs` from the repository root to rebuild the logo and the coins.

## Submit a change

Keep each pull request to one change. Describe the effect and how you tested it. Add a regression test for a bug fix.

Read the [Refercent Contributor License Agreement](CONTRIBUTOR_LICENSE_AGREEMENT.md). If you agree, check the box in your first pull request.
