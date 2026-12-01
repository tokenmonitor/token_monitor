## Summary

<!-- What changed and why -->

## Test plan

- [ ] `make -C macos/rust test` (macOS) and `make -C windows test` (Windows), whichever you touched
- [ ] `make -C common test` when shared code changed
- [ ] Manual check: menu bar / tray, sign-in, settings (if applicable)
- [ ] New user-visible strings go through `tr!` / `@tr` and the catalogs (`python3 common/scripts/i18n/check.py --complete`)

## Notes

<!-- Screenshots, breaking changes, docs updates -->
