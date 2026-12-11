# Shared Smoothie host components

Initial extraction source: smoothie-sim, revision 5193cfacf0c4ca71ecbd9400226500eaba8a1252.
The simulator declares its non-overlay source GPL-2.0-or-later; LICENSE preserves its GPL version 2 text.
V2 Pin and callback-context headers were extracted without content changes. The provenance inventory records their original paths and exact input digests.
These adapters retain the simulator cooperative callback scheduling assumptions; they do not establish physical hardware or general thread safety.
Adapted firmware overlay files retain their separate GPL-3.0-or-later license if extracted later.

The deterministic V2 step timer, callback scheduler, HAL timer entry points and their two behavior tests are unchanged extractions from the same simulator revision. They retain cooperative deterministic clock assumptions; interactive wall-clock driving remains a consumer responsibility. Their exact original digests are in extraction-provenance.json.

Per-file extraction audit on 2026-11-16: all 11 entries in extraction-provenance.json match both the recorded digests and the original Git revision, including headers, three implementation files, three tests and the staging tool. The inventory now maps every original path to its canonical path and records its license basis. None contains a separate copyright or adapted-code notice; the classification follows the source revision README project declaration, excludes overlay and the separately attributed Carvera-derived memory code, and preserves the original license text. This audit covers these 11 extracted files, not every firmware or simulator dependency.

The firmware instrumentation patcher is a twelfth unchanged extraction from the same revision, digest 8779e81a00aca7de755aafa620601b0f1ecdf8b966aa3c23e28d1b191c9252b8. It has the same root project license basis and no separate adapted-code notice. Simulator forwarding and direct server consumption use its canonical source. V2 and V1 regressions passed; all 720 generated server firmware files matched the original patcher on identical firmware input. The initial comparison against a different native-build firmware snapshot was rejected and is not equivalence evidence.

Following the unchanged extraction audit, the canonical Pin adapter was extended with token-owned composable input providers. Its original extraction digest remains recorded; current content and the change description are recorded separately. It is no longer byte-identical to the original revision. The same license and attribution apply.

The V2 analog-input, pulse-width modulation and serial-peripheral device headers, plus the existing pulse-width modulation behavior test, are four additional unchanged extractions from the same revision. Their original files match that Git revision and recorded digests. The analog-input header deliberately retains its existing simulator-state fallback through the consumer-provided sim_runtime.h; native startup hooks remain isolated server staging adaptations. The serial devices preserve the existing thermocouple fault model and motor datagrams; this extraction adds no hardware capability.

The synthetic first-order thermal core originated in this Smoothie Server implementation, extracted with namespace/include changes into smoothie::models. It models analytic ambient heat loss and beta thermistor conversion; it is not calibrated physical behavior. The existing server API forwards to the shared types.

Current extraction readback on 2026-11-16 verified all 16 original input digests against the recorded Git revision and all 16 canonical digests against the provenance inventory. Pin and ADC are documented extensions; original digests remain unchanged. Full shared native/V2/V1 fault integration passed; this does not extend the license audit to other combined firmware dependencies.
