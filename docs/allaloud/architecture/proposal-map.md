# Proposal reconciliation

Canonical active set retains six existing base changes (identity, BlindBase, lab, Mac foundation, extension architecture, Windows stabilization), imports the ten B2 proposals with strengthened requirements, brings forward offline natural voices and adds one cross-platform native qualification follow-on. Historical archived changes unchanged. B1's nine proposed directories are not imported into this active set; their independent source refs and acceptance distinctions remain in the canonical register. Supersession is a specification decision only, not archive or implementation acceptance. Existing branch owners must reconcile newer deltas rather than overwrite active implementation.

| B1 proposal | Canonical owner(s) |
|---|---|
| define-macos-session-safety | stabilize-windows-baseline (portable safety substrate), implement-macos-native-foundation, harden-accessible-configuration-and-localization, qualify-cross-platform-native-acceptance |
| define-macos-ax-provider | define-semantic-accessibility-contracts, define-semantic-event-arbitration, unify-text-and-review-semantics, native foundation |
| define-macos-input-profiles | unify-semantic-command-profiles, native foundation |
| define-macos-text-web-providers | unify-text-and-review-semantics, evolve-shared-document-navigation, native foundation |
| define-macos-speech-audio | evolve-semantic-output-policy, native foundation, integrate-offline-natural-voices |
| define-macos-braille-transport | introduce-braille-presentation-contract, native acceptance |
| define-macos-app-qualification | qualify-application-workflow-compatibility, establish-blindbase-integration-testing |
| define-macos-optional-modalities | evolve-extension-trust-and-lifecycle, prepare-cross-platform-extension-architecture, output/config, explicit deferrals |
| define-macos-native-qualification | qualify-cross-platform-native-acceptance, establish-windows-validation-lab |

B2: retain all ten change IDs, refine their contract references and add executable scenarios rather than create duplicate semantic modules. Existing extension architecture is the interface/declarative foundation; evolve-extension-trust-and-lifecycle owns trust/lifecycle and not duplicate core schema. Existing Windows stabilization and lab keep their own runtime and fixture requirements; new cross-platform native acceptance specifies only additional evidence/qualification. Natural voices source branch remains existing implementation owner. Identity and foundation setup remain separate. Baseline proposal tasks not treated as completed merely because another branch has code; imported voice tasks reset unchecked in this spec-only branch; evidence remains in implementation history. No GPL reuse change imported or restricted research accessed.


Founder follow-on (2026-12-13): establish-seamless-multilingual-speech
adds a distinct observable multilingual acceptance capability, extending
the existing AA-SPK-04 and locale/text requirements rather than replacing
their historical source crosswalk. The original 129 canonical entries,
331 source rows and all historical checked tasks remain unchanged.
New ML acceptance IDs are independent founder requirements.


Founder follow-on: evaluate-accessible-cross-platform-ui-renderer is a
deferred research capability. No historical crosswalk or existing gate
is superseded.
