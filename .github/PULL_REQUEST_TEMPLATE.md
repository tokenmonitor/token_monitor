## Summary

<!-- What changed and why -->

## Test plan

- [ ] `make -C macos/swift test` (required: full app-host suite incl. auth, pollers, Cursor)
- [ ] Manual check: menu bar / sign-in / preferences (if applicable)
- [ ] Windows parity: ported in `windows/` or tracked in windows-parity issue #__ (required when `macos/swift/TokenMon/`, `macos/swift/TokenMonTests/` or `macos/swift/Tests/` change; see CONTRIBUTING.md)

`make -C macos/swift test-core` is an optional CLT-only smoke; it does not cover auth, pollers, or UI.

## Notes

<!-- Screenshots, breaking changes, docs updates -->
