## 12. Working agreements

- **Branching:** trunk-based with short-lived branches; PRs need one review and green CI. **Commits:** Conventional Commits, DCO sign-off ( `git commit -s` ).

- **ADRs/RFCs:** required for any change to the plugin API, `tpms-proto` , or the project file format.

- **Releases:** minor every 6 to 8 weeks, nightly on a separate channel, SemVer for the SDK and WIT packages (versioned independently of the app).

- **Docs:** an mdBook site with user guide, plugin guide, protocol reference, and architecture. Treat docs as a deliverable of each phase, not a final task.
