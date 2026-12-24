# Project rules

1. Everything is written in Rust.
2. Everything is tested, including that every API call behaves exactly as expected.
3. Everything tested is documented, and all API docs come from real tests.
4. Testing may use real accounts, guarded: back up first, and tests may change or delete only items they created themselves.
5. No existing bridges or projects in between. We build our own from scratch.
6. Every app gets its own MCP server.
7. Every GUI integration is sketched before it is built.
8. Apps can be self-hosted and are available on the web.
9. Apps are desktop only for now, with phones later. The framework must still in theory work everywhere.
10. Everything is listed only once, like a normalized database.
11. Everything is always up to date.
12. No passwords, tokens or personal data in the repository, including in recorded test responses.
13. Established encryption libraries are allowed. We never write our own cryptography.
14. Design follows [WCAG 2.2](https://www.w3.org/TR/WCAG22/) at level AA.
15. Rust code follows the [Google Rust style guide](https://google.github.io/styleguide/rustguide.html).
