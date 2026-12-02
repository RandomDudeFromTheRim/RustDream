# Owner-backed vars views

Native datum vars values retain the owner and use its reference counter
(`0x1015ad50`, `0x10224600`, `0x10223d50`). Obj/image getters use corresponding
owner-specific views. These are behavior findings from the separate byond-re
workspace; no native implementation is copied here.

The fixture verifies owner survival and final release, counter normalization,
multiple aliases in lists/fields/globals, stable cached identity, explicit deletion,
bad `del(view)`, obj/image owners, deletion through a containing object and a view
held across sleep. The custom native writer waits for the sleeping case; the
harness sequence drives that same case to completion on the VM.

T11 also requires final root-frame settlement after a resumed chain completes.
Native oracles are generated, never stored by hand. This fixture does not certify
all contents/vis/overlay/filter/dir view kinds, or all world/area/turf/client views.
