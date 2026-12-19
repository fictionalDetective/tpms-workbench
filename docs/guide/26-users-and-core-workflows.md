## 26. Users and core workflows

|User|Goal|What they need most|
|---|---|---|
|Design engineer|Produce a manufacturable lattice<br>and send it to CAD|Fast iteration, trustworthy STEP,<br>thickness and porosity numbers|
|Researcher|Compare formulas and parameters,<br>run simulations|Parameter sweeps, plugin solvers,<br>reproducible projects|
|Educator or<br>hobbyist|Explore and visualise TPMS shapes|Presets, beautiful live preview,<br>easy sharing|
|Plugin author|Extend the app|A clear panel API and a dev mode<br>with logs|


**Seven workflows the UI must make effortless** (each has a click or step budget used in usability tests):

1. **First model:** open the app, choose a preset, see it live, change a slider. _Budget: under 30 seconds, 3 actions._

2. **Design a lattice:** choose the model mode, set specimen dimensions, cell distribution, target wall thickness and target relative density; check the metrics. _Under 2 minutes._

3. **Validate and export:** run the fit, review the error heatmap and thickness/density report, export STEP, STL, CSV and the project archive. _Under 5 actions after design is done._

4. **Compare variants:** duplicate a design, change one parameter, view both side by side. _Under 1 minute._

5. **Run a heavy job elsewhere:** choose a remote provider, submit, come back later, resume. _Under 5 actions once the provider exists._

6. **Gradient design:** choose Gradient mode, bind distribution functions to target thickness, level or target density, preview the map and metrics, fit and export. _Under 3 minutes._

7. **Heterogeneous design:** choose Heterogeneous mode, assign families and parameters to regions, preview interfaces, validate each body, export the STEP compound. _Under 4 minutes._
