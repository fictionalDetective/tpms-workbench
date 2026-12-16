# Governance

## Model

Benevolent maintainer, for now. The repository owner has final say; everything below
describes how that say is normally exercised, so that decisions are predictable and
recorded rather than re-litigated.

## Roles

| Role | Responsibility |
| --- | --- |
| Maintainer | Merge rights, release tagging, appointing reviewers, final call in a deadlock |
| Reviewer | Review pull requests in their area; may merge with maintainer approval |
| Contributor | Anyone with a merged pull request, or a reviewed issue |

The maintainer list is deliberately short. It grows when a contributor has landed
several substantial pull requests and wants the responsibility.

## How decisions are made

1. **Ordinary changes** — a pull request that passes the gate and touches no decision
   record. One reviewer approval merges it.
2. **Changes to a decision** — anything public API, dependency policy, file format,
   numeric tolerance or licensing. Requires a record in `docs/decisions/` and maintainer
   approval. The record states the alternatives rejected, so the question stays closed.
3. **Deadlock** — the maintainer decides, and the reasoning is written into the decision
   record.

Discussion happens in issues. A long debate in a pull request is a sign the plan was
not agreed first.

## Releases

Tagged `vX.Y.Z` on `main`, from a commit where `cargo xtask check --full` passes.
Release notes list the tasks closed since the previous tag. Phase gates are described
in the guide; no release is cut before its phase gate is met.

## Changing this document

A pull request that edits this file needs maintainer approval and a note in the
description explaining what changed about who decides what.
