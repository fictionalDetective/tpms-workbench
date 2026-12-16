## Task

<!-- Task ID from docs/guide/INDEX.md, e.g. P0-07. One task per pull request. -->

## What changed

<!-- Two or three lines. What is different for a user or a caller now? -->

## Gate

```text
cargo xtask check --full
PASS ...
```

## Deviations

<!-- Anything done differently from the task card or the guide, and why.
     "None" is a valid answer. Silent scope creep is not. -->

## Checklist

- [ ] `cargo xtask check --full` passes locally
- [ ] Commits signed off (`git commit -s`) under the DCO
- [ ] New public items have doc comments
- [ ] A test covers the new behaviour
- [ ] No new dependency without a reason in this description
- [ ] `docs/PROGRESS.md` has one new line
- [ ] A decision record in `docs/decisions/` if a decision was made
