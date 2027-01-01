## Before any work
- Read `docs/architecture.md` ("The same in every app") and follow
  `docs/steps.md`. Give both to every subagent that writes or tests code.

## Delegation
- Do small tasks yourself. Spawn a subagent only for broad searches, noisy
  output, or independent work touching separate files.
- Give each subagent: the goal, the files, the check that proves it's done.
- Search with Explore, implement with builder, review risky changes with
  reviewer.
- Never run two builders on the same files.
- No agent teams.
- Filter test and build output to errors and the last 100 lines.
