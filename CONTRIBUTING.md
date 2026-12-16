# Contributing

## The one rule

`cargo xtask check` must pass before a pull request is opened. If it fails, paste the
`FAIL` line and the log path in the pull request description — do not paste the log.

## Developer Certificate of Origin

Every commit must be signed off:

```powershell
git commit -s -m "feat(field): implicit surface AST (P0-11)"
```

That appends a trailer:

```
Signed-off-by: Your Name <you@example.com>
```

The sign-off certifies the [Developer Certificate of Origin, version 1.1](https://developercertificate.org/).
It is a statement that you wrote the change or have the right to submit it under the
project licence. Commits without a trailer are rejected; amend with
`git commit --amend -s --no-edit` rather than opening a second commit.

The DCO check is not a workflow file — it runs as a GitHub App on the repository and
must be enabled once by a maintainer.

## Working method

1. **One task per branch, one task per session.** Take the task ID from the guide
   (`docs/guide/INDEX.md` maps IDs to sections) and open its card in `docs/tasks/`.
2. **Plan before code.** State the files, the public API, the tests and the risks.
   Ten lines. Then implement.
3. **Tests first.** A change with no test is a change nobody can check.
4. **Small diffs.** One concern per pull request, roughly 400 lines or fewer. If the
   plan touches more than three files or two concerns, split it.
5. **Stop after three attempts** on the same failure. Report what was tried and what
   was learned. Retrying a broken approach is how progress is lost.

## Commit messages

`type(scope): summary (TASK-ID)`

| Type | Use |
| --- | --- |
| `feat` | New behaviour |
| `fix` | Corrected behaviour |
| `chore` | Tooling, configuration, dependencies |
| `docs` | Documentation only |
| `test` | Tests only |
| `refactor` | No behaviour change |

Example: `feat(trace): Newton projection with seeded start points (P1-04)`

## Code standards

- Every `.rs` file starts with `// SPDX-License-Identifier: Apache-2.0`.
  `cargo xtask spdx` enforces it.
- Every new public item has a doc comment.
- No `unsafe`. The workspace forbids it.
- No `unwrap`, `expect`, or panicking index on data-dependent paths.
- No new dependency without an agreed reason in the pull request. The licence allowlist
  in `deny.toml` decides whether it is even possible.
- Never silence a lint. Fix the code, or argue for the lint in the pull request.
- Deterministic code paths stay deterministic: fixed reduction order, no dependence on
  thread count or SIMD width.

## Decisions

Anything that changes a public API, a dependency policy, a file format or a numeric
tolerance needs a decision record in `docs/decisions/` before it is merged. One page:
status, context, decision, consequences, alternatives rejected.

## Reporting bugs

Open an issue with the bug template. Include the tail of `cargo xtask check` and your
`rustc --version`. Security problems do not go in issues — see [SECURITY.md](SECURITY.md).

## Conduct

Participation is covered by the [Code of Conduct](CODE_OF_CONDUCT.md).
