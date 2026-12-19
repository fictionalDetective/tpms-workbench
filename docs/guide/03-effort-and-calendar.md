## 3. Effort and calendar

Phases 0 and 1 are estimated task by task (Sections 15 and 18). Phases 2 to 5 are **rough, plus or minus 50 percent** ; replace each with a task table like the ones in Sections 15 and 18 when the previous phase is about 70 percent done, because by then you will know much more.

|Phase|Effort<br>(dev-days)|One developer (with<br>1.5x buffer)|Three developers (about 80<br>percent efficiency, 1.5x buffer)|
|---|---|---|---|
|0 Foundation|22|about 7 weeks|about 3 weeks|
|1 Geometry spike|61|about 18 weeks|about 8 weeks|
|2 Workbench MVP<br>(v0.1)|140-160 (provisional,<br>pending P2-00)|about 42-48 weeks|about 18-20 weeks|
|3 Plugin platform<br>(v0.2)|70|about 21 weeks|about 9 weeks|
|4 Remote compute<br>(v0.3)|60|about 18 weeks|about 8 weeks|
|5 WASM and<br>scripting (v0.4)|50|about 15 weeks|about 6 weeks|
|**Total to v0.4**|**403-423**|**about 121-127<br>weeks**|**about 50-53 weeks**|


The Phase 2 range (up from 90 developer-days) covers the purpose scope recorded in Section 19: three modelling modes, target relative density with calibration, true uniform thickness gated by P2-00, multi-body compound assembly, and STEP/STL/CSV/project exports. The P2-00 spike has a 5-10 day time-box; if it fails and a fallback is selected, replace the Phase 2 figure again before writing the task table.

The three-developer figure is close to the 50-week roadmap in the first draft of this guide, which assumed a small full-time team. **A solo developer should expect roughly two and a half years to v0.4 working full time, and about three times longer part time (10 to 15 hours a week).** If that is too long, the options are to narrow scope (ship v0.1 and the plugin platform, defer remote compute and WASM), or to cut Phase 1 ambition (fallback (c) in Section 18.1) so a useful release appears sooner.


#### **Milestones (use these as the public-facing checkpoints):**

|Milestone|When|Meaning|
|---|---|---|
|M0|End of Phase 0|Installer works; CI and licensing in<br>place|
|M1|Layout gate, about 3 weeks into<br>Phase 1 for a team|Decision D-001 made; the project<br>knows its patch strategy|
|M2|End of Phase 1|First valid STEP solid, validated in<br>FreeCAD and a commercial CAD tool|
|M3|v0.1, date set after P2-00|Usable workbench: design and<br>validate uniform, gradient and<br>heterogeneous specimens with<br>target thickness/density; export<br>STEP, STL, CSV and `.tpms`|
|M4|v0.2|Third-party plugins possible|
|M5|v0.3|Remote compute works and survives<br>failures|
|M6|v0.4|Sandboxed WASM plugins and<br>scripting|


**Do not announce the project publicly before M2.** Before then you cannot honestly claim the core idea works, and the first impression matters for an open-source project. A public repo and a readme that says "early development" is fine.
