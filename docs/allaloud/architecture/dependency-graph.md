# Implementation dependency graph (normative staged packages)

A source substrate is not an accepted release. Cross-platform engine changes are shared, native qualification is independent: Windows does not wait for Mac, Mac does not wait for Windows, Linux blocks neither. W0-MAC-PILOT can proceed native-only without redefining ports. W0-BRL-DESIGN feasibility starts before interface freeze; W4-BRL requires contract approval. Optional features separately gated.

```mermaid
flowchart TD
  W0_INTEGRATION["W0-INTEGRATION a7 + e4 evidence"]
  W0_IDENTITY["W0-IDENTITY base"]
  W0_CONTRACT["W0-CONTRACT C0"]
  W0_LAB["W0-LAB evidence infrastructure"]
  W0_BRL_DESIGN["W0-BRL-DESIGN feasibility only"]
  W1_ARBITRATION["W1-ARBITRATION C1 envelope/reducer"]
  W1_COMMAND["W1-COMMAND C1 admission + existing profile adapter"]
  W1_HOST["W1-HOST common host attachment / owner integration"]
  W1_WINDOWS["W1-WINDOWS C2 native safety"]
  W1_MAC["W1-MAC C3 native safety + vertical slice"]
  W1_LINUX["W1-LINUX C4 capability-gated Linux input adapter"]
  W2_OUTPUT["W2-OUTPUT C5 output epochs and policy"]
  W2_VOICE["W2-VOICE existing Windows provider extension and qualification"]
  W2_CONFIG["W2-CONFIG settings/profile/localization"]
  W3_TEXT["W3-TEXT C5 text and object review"]
  W3_WEB["W3-WEB shared virtual document"]
  W3_BB["W3-BB corrected app comparison"]
  W4_BRL["W4-BRL shared translation, native transport"]
  W3_APP_FIXTURES["W3-APP-FIXTURES reusable application fixture and task plan"]
  W3_APP_WIN["W3-APP-WIN WIN task execution"]
  W4_EXT_BASE["W4-EXT-BASE declarative pilot on first qualified target (initial Windows; switch target via coordinator)"]
  W4_EXT_TRUST["W4-EXT-TRUST trust/rollback + opt-in tools"]
  W3_APP_MAC["W3-APP-MAC MAC task execution"]
  W3_APP_LINUX["W3-APP-LINUX LINUX task execution"]
  W5_QUALIFY_WIN["W5-QUALIFY-WIN Windows release evidence"]
  W5_QUALIFY_MAC["W5-QUALIFY-MAC macOS release evidence"]
  W5_QUALIFY_LINUX["W5-QUALIFY-LINUX Linux release evidence"]
  W5_QUALIFY_BRL["W5-QUALIFY-BRL Braille-first qualification"]
  W0_MAC_PILOT["W0-MAC-PILOT existing native pilot evidence, no port edits"]
  W0_ML_RESEARCH["W0-ML-RESEARCH isolated design and evidence"]
  W2_ML_WIN["W2-ML-WIN shared and Windows implementation"]
  W5_ML_WIN["W5-ML-WIN Israeli closed alpha acceptance"]
  W0_UI_EVAL["W0-UI-EVAL deferred renderer comparison"]
  W0_INTEGRATION --> W0_UI_EVAL
  W0_INTEGRATION --> W0_ML_RESEARCH
  W0_ML_RESEARCH --> W2_ML_WIN
  W2_OUTPUT --> W2_ML_WIN
  W2_VOICE --> W2_ML_WIN
  W2_CONFIG --> W2_ML_WIN
  W2_ML_WIN --> W5_ML_WIN
  W5_QUALIFY_WIN --> W5_ML_WIN
  W0_INTEGRATION --> W0_IDENTITY
  W0_INTEGRATION --> W0_CONTRACT
  W0_INTEGRATION --> W0_LAB
  W0_INTEGRATION --> W0_BRL_DESIGN
  W0_CONTRACT --> W1_ARBITRATION
  W1_ARBITRATION --> W1_COMMAND
  W1_COMMAND --> W1_HOST
  W2_OUTPUT --> W1_HOST
  W1_HOST --> W5_QUALIFY_WIN
  W1_HOST --> W5_QUALIFY_MAC
  W1_HOST --> W5_QUALIFY_LINUX
  W1_COMMAND --> W1_WINDOWS
  W0_LAB --> W1_WINDOWS
  W1_COMMAND --> W1_MAC
  W1_COMMAND --> W1_LINUX
  W1_COMMAND --> W2_OUTPUT
  W2_OUTPUT --> W2_VOICE
  W1_WINDOWS --> W2_VOICE
  W1_COMMAND --> W2_CONFIG
  W2_OUTPUT --> W2_CONFIG
  W1_COMMAND --> W3_TEXT
  W2_OUTPUT --> W3_TEXT
  W3_TEXT --> W3_WEB
  W1_ARBITRATION --> W3_WEB
  W1_WINDOWS --> W3_BB
  W1_ARBITRATION --> W3_BB
  W3_WEB --> W3_BB
  W0_BRL_DESIGN --> W4_BRL
  W0_CONTRACT --> W4_BRL
  W2_OUTPUT --> W4_BRL
  W3_TEXT --> W4_BRL
  W0_LAB --> W3_APP_FIXTURES
  W0_CONTRACT --> W3_APP_FIXTURES
  W3_APP_FIXTURES --> W3_APP_WIN
  W3_WEB --> W3_APP_WIN
  W2_CONFIG --> W3_APP_WIN
  W1_WINDOWS --> W3_APP_WIN
  W0_CONTRACT --> W4_EXT_BASE
  W1_COMMAND --> W4_EXT_BASE
  W3_APP_WIN --> W4_EXT_BASE
  W4_EXT_BASE --> W4_EXT_TRUST
  W3_APP_FIXTURES --> W3_APP_MAC
  W3_WEB --> W3_APP_MAC
  W2_CONFIG --> W3_APP_MAC
  W1_MAC --> W3_APP_MAC
  W3_APP_FIXTURES --> W3_APP_LINUX
  W3_WEB --> W3_APP_LINUX
  W2_CONFIG --> W3_APP_LINUX
  W1_LINUX --> W3_APP_LINUX
  W0_LAB --> W5_QUALIFY_WIN
  W1_WINDOWS --> W5_QUALIFY_WIN
  W2_VOICE --> W5_QUALIFY_WIN
  W2_CONFIG --> W5_QUALIFY_WIN
  W3_APP_WIN --> W5_QUALIFY_WIN
  W3_BB --> W5_QUALIFY_WIN
  W1_MAC --> W5_QUALIFY_MAC
  W2_OUTPUT --> W5_QUALIFY_MAC
  W2_CONFIG --> W5_QUALIFY_MAC
  W3_APP_MAC --> W5_QUALIFY_MAC
  W1_LINUX --> W5_QUALIFY_LINUX
  W2_OUTPUT --> W5_QUALIFY_LINUX
  W3_APP_LINUX --> W5_QUALIFY_LINUX
  W4_BRL --> W5_QUALIFY_BRL
  W0_INTEGRATION --> W0_MAC_PILOT
```

Topological order: W0-INTEGRATION, W0-IDENTITY, W0-CONTRACT, W0-LAB, W0-BRL-DESIGN, W1-ARBITRATION, W1-COMMAND, W1-WINDOWS, W1-MAC, W1-LINUX, W2-OUTPUT, W2-VOICE, W2-CONFIG, W3-TEXT, W3-WEB, W1-HOST, W3-BB, W4-BRL, W3-APP-FIXTURES, W3-APP-WIN, W4-EXT-BASE, W4-EXT-TRUST, W3-APP-MAC, W3-APP-LINUX, W5-QUALIFY-WIN, W5-QUALIFY-MAC, W5-QUALIFY-LINUX, W5-QUALIFY-BRL, W0-MAC-PILOT, W0-ML-RESEARCH, W2-ML-WIN, W5-ML-WIN, W0-UI-EVAL.

See work-packages.csv for exclusive paths and gates. Shared runtime owner serializes W1-ARBITRATION and W1-COMMAND; native owners cannot alter shared ports. Lab and native fixture edits coordinated. Heavy builds remote, one local heavy job at a time, stop below 5GiB free.

Developer Preview subset: see developer-preview.md and developer-preview-acceptance.csv. The technical dependency graph is unchanged. Active staffing is consolidated per developer-preview-delivery-team.md and the active delivery owner columns in work-packages.csv: W2 serializes shared product integration, W1-WINDOWS owns Windows, W1-MAC owns Mac/Linux, W5 owns independent lab/application qualification. Existing full product gates remain normative.


Multilingual follow-on adds only the three indicated nodes. W0-ML-RESEARCH
can start now from W0-INTEGRATION. W2-ML-WIN additionally requires actual
accepted settings persistence/restart and D0/W2 design approval.
W5-ML-WIN gates the Israeli closed alpha, not the internal Developer
Preview or other platform qualification. No cross-platform dependency added.

Reconciliation note: the f33a6319 baseline already contained the three
W1-HOST -> W5-QUALIFY-{WIN,MAC,LINUX} edges in this normative graph but
omitted them in work-packages.csv. This documentation change restores the
missing CSV dependencies, preserving the existing graph and gate intent.
No native cross-platform dependency or release acceptance is added.


W0-UI-EVAL is deferred; no additional dependency on existing platform qualification.
