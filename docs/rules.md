# Project rules

1. Use Rust only. Existing libraries are fine, so that we don't rebuild what others have made.
2. Build our own connections, with no existing bridges in between. Never write our own cryptography.
3. Give every app its own MCP server.
4. Follow [WCAG 2.2](https://www.w3.org/TR/WCAG22/) at level AA.
5. Try to list everything only once.
6. Nothing a user does in the apps may require a terminal. Terminal commands stay optional.

How we work day to day is in [development practices](development.md).
