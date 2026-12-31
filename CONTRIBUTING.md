# Contributing

## Development

Tools are managed with [mise](https://mise.jdx.dev) and checks run through
[hk](https://hk.jdx.dev):

```bash
mise install   # Rust, hk and the linters, at the versions in mise.lock
hk install     # pre-commit (formatting and lint) and pre-push (secrets, tests) hooks
```

See [CLAUDE.md](CLAUDE.md) for build, test, lint, and format commands.

## Releasing

1. Bump the version in `Cargo.toml`.

2. Run `cargo build` to update `Cargo.lock`.

3. Commit both files:

   ```bash
   git commit -m "Bump version to vX.Y.Z"
   ```

4. Push to `main`.

5. Tag the commit and push the tag:

   ```bash
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

Pushing the tag triggers the release workflow. It checks that the tag matches
the `Cargo.toml` version, builds binaries for all targets (x86_64 Linux musl, x86_64 macOS, aarch64 macOS, universal macOS), publishes a GitHub release with zip archives and auto-generated release notes, and runs `cargo publish` to release to crates.io, then updates the Homebrew tap.

The release workflow uses the same mise-managed Rust as CI and local builds. It
also runs, without publishing anything, on pull requests that change
`release.yaml`, `mise.toml`, `mise.lock`, `Cargo.toml`, `Cargo.lock` or
`alfred/`, and from the Actions tab, so a broken release shows up before a tag
is pushed.

The Mac binaries are signed with a Developer ID certificate and notarized by Apple, for tags and for runs started by hand on `main`. If Apple rejects them, nothing is published. This needs an `apple-signing` environment, limited to `v*` tags and the `main` branch, with these secrets:

- `APPLE_CERTIFICATE_P12`: the "Developer ID Application" certificate and its private key, exported as a .p12 file and base64-encoded
- `APPLE_CERTIFICATE_PASSWORD`: the password of the .p12 file
- `APPLE_NOTARY_KEY`: the contents of an App Store Connect API key's .p8 file
- `APPLE_NOTARY_KEY_ID` and `APPLE_NOTARY_ISSUER_ID`: that key's IDs

The workflow requires a `CARGO_REGISTRY_TOKEN` secret set in the repository settings with a crates.io API token that has publish permission for the `timeturner` crate, and a `TAP_DEPLOY_KEY` secret holding a deploy key
with write access to `jrduncans/homebrew-timeturner`.
