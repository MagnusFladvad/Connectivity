## Delegation
- Do small tasks yourself. Spawn a subagent only for broad searches, noisy
  output, or independent work touching separate files.
- Give each subagent: the goal, the files, the check that proves it's done.
- Search with Explore, implement with builder, review risky changes with
  reviewer.
- Never run two builders on the same files.
- No agent teams.
- Filter test and build output to errors and the last 100 lines.

## Finding code
- Use Graphify to find where things are, before searching or opening files.
  Install it with `uv tool install graphifyy==0.9.139`. Build the graph, and
  rebuild it after changes, with `graphify extract . --code-only`.
- `graphify def NAME` gives where something is defined, and
  `graphify outline FILE` what a file holds.
- Don't rely on it for what calls what or what a change affects: it misses
  most method calls in Rust and doesn't say so. Search the code for that.
- If it can't be installed or finds nothing, search as usual.
