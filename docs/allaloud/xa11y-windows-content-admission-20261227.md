# Windows UIA value acquisition checkpoint

Review of the native migration uncovered inherited paths that acquired UIA values
or TextPattern text before checking whether the element was protected. In
particular, the metadata cache included raw Value and RangeValue, and an error or
missing password property was previously interpreted as false in parts of the
window viewer.

- The local UIA bridge now admits a text acquisition only on an explicit
  Boolean false from GetCurrentPropertyValueEx(IsPassword, ignore-default=true).
  It rejects unsupported, invalid, true and coercible non-Boolean variants.
  Known native edit handles additionally require a successful class/style check
  without ES_PASSWORD; Win32 fallback requires the matching focused handle.
- The focus, visible text, viewer and Value/RangeValue snapshot paths use this
  admission before asking for raw content. Cached tree requests now carry
  pattern-availability metadata instead of raw values, and value-bearing nodes
  are revalidated on their live handles. Protected nodes do not yield child
  value reads. Direct Word cell/heading/paragraph/link content paths also check
  admission; advanced Office workflows are outside the initial beta matrix.
- Unit checks cover strict VARIANT admission and the absence of raw values from
  metadata property arrays. Both structural IUIAutomation line ratchets remain
  exactly 250 (outside bridge) and 24 (bridge).

Local Windows GNU strict Clippy and formatting passed on the main checkpoint
during development; the final commit requires exact hosted x64/ARM64 execution
of all tests. No actual desktop, password field, or user content was accessed.
The new metadata/value split adds native calls and may change providers'
availability behavior. This is a safety-first change, not a performance claim:
real synthetic password/edit, document/selection and comparative latency tests
remain required. Bulk metadata (including accessible labels), provider-supplied
role integrity, native races between checks and reads, document publication and
bounded/cancellable provider work still require native qualification. Never
claim hardened behavior for malicious providers or permission changes solely
from this unit test; keep the protected-content and full native gates open.

Reference: Microsoft UI Automation
[GetCurrentPropertyValueEx](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getcurrentpropertyvalueex).
