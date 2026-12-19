## 4. Risk register

Likelihood (L) and impact (I) use Low, Medium, High. Review this table at the end of every phase and whenever an early signal appears.

|ID|Risk|L|I|Early signal|Mitigation or fallback|
|---|---|---|---|---|---|
|R1|Patch layout strategy<br>does not work (Section<br>18.1)|M|H|P1-00 report inconclusive;<br>non-disc regions|Fallbacks (a), (b), (c) with<br>pre-agreed triggers|
|R2|Clipped-cell assembly<br>leaves gaps or<br>inconsistent orientation|M|H|Edge-use check fails;<br>FreeCAD reports an open<br>shell|Synthetic solids first;<br>strict topology validator;<br>check curve sharing<br>before fitting|


|ID|Risk|L|I|Early signal|Mitigation or fallback|
|---|---|---|---|---|---|
|R3|STEP accepted by one<br>CAD tool and rejected by<br>another|M|H|Interop matrix shows red<br>cells|Test both schemas (D-<br>006); compare with files<br>from FreeCAD export;<br>reduce the entity subset|
|R4|Fit control-point counts<br>explode for complex<br>fields|M|M|Budget hit on many<br>patches|Better layout (fewer<br>distorted quads), adaptive<br>resolution (D-005),<br>tolerance guidance in the<br>UI|
|R5|GPU and CPU results drift|M|M|Conformance test margins<br>shrink|f64 polish stage; cell-local<br>coordinates; keep the<br>CPU reference<br>authoritative|
|R6|wgpu, egui, and eframe<br>version skew blocks<br>builds|H|L|Upgrade PRs fail to<br>compile|Pin exact versions;<br>upgrade them together in<br>a dedicated PR; read each<br>crate's release notes first|
|R7|Team is new to Rust,<br>wgpu, or NURBS;<br>knowledge held by one<br>person|M|M|Reviews pile up on one<br>person; slow PRs|Pair on the geometry core;<br>write ADRs; rotate<br>reviewers; spend week 1<br>on learning spikes|
|R8|SmartScreen or antivirus<br>flags the installer|H|M|Warnings on first<br>downloads|Code signing from the<br>first public release; build<br>attestations; submit false-<br>positive reports|
|R9|Plugin API churn breaks<br>authors|M|H|Frequent protocol<br>changes in Phase 3|Freeze<br>`tpms-proto`v1<br>early; conformance kit;<br>test with a real outside<br>author|
|R10|A dependency introduces<br>an incompatible license|L|H|`cargo deny`failure|Gate is mandatory; legal<br>review before any LGPL or<br>custom license|
|R11|Scope creep into building<br>FEA or CFD inside the<br>core|H|M|Feature requests for<br>solvers in core issues|Keep simulation strictly in<br>plugins; publish a scope<br>statement in the README|
|R12|Remote provider terms or<br>costs change|M|M|Adapter breaks; pricing<br>changes|Providers are adapters,<br>not core; support bring-<br>your-own-server first|
|R13|A key dependency (for<br>example CubeCL) is too<br>immature|M|M|D-002 experiment shows<br>poor ergonomics or bugs|Hand-written WGSL plus<br>a CPU twin is the planned<br>fallback|


|ID|Risk|L|I|Early signal|Mitigation or fallback|
|---|---|---|---|---|---|
|R14|Preview is too slow on<br>integrated GPUs|M|M|Frame times above budget<br>on low-end hardware|Resolution scaling while<br>interacting; reduced step<br>counts; CPU-assisted<br>preview tier|
|R15|Maintainer burnout or<br>funding gap|M|H|Declining commit rate;<br>unanswered issues|Narrow scope; document<br>governance; recruit co-<br>maintainers early; decide<br>on an open-core boundary<br>only if revenue is needed|
|R16|True uniform thickness<br>self-intersects or misses<br>tolerance near high<br>curvature|M|H|P2-00 thickness error or<br>self-intersection check<br>fails; thin walls collapse|P2-00 spike with criteria<br>written first; curvature<br>warnings and feasible range;<br>fallback to nominal field<br>offset or STL-only true<br>thickness, recorded in D-011|
|R17|Relative-density<br>calibration fails or is too<br>slow|M|M|Target not reached within<br>iteration budget; density<br>sweep times out|Bounded iterations and typed<br>infeasible-target error with<br>suggested range; per-cell<br>cache; pre-check against<br>thickness limits|
|R18|Gradient or<br>heterogeneous compound<br>is invalid at interfaces|M|H|Per-body closure passes<br>but FreeCAD rejects the<br>assembly; interface gaps<br>or duplicate faces|Validate every body and the<br>whole compound; retain<br>interface caps; test a<br>compound in FreeCAD early;<br>report failing region IDs|
|R19|STL/CSV output invites<br>the wrong expectation|M|M|Preview mesh exported as<br>STL; non-watertight shell;<br>CSV columns drift|STL only from validated<br>B-rep with chordal tolerance<br>and shell checks; versioned<br>CSV with golden files; tier<br>warnings in the export dialog|
|R20|Purpose scope makes<br>Phase 2 miss its estimate<br>or date|H|H|P2-00 overruns 10 days;<br>UI total grows past 116<br>days; purpose gates not<br>covered|Re-baseline after P2-00;<br>time-box the spike; cut<br>optional U-08, U-16 and<br>third usability round; never<br>cut the purpose acceptance<br>gates|
