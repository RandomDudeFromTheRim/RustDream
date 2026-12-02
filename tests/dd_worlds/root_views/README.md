# Owner lifetime evidence

This is a standalone ownership diagnostic; the covered vars cases now match.
Run `python tools/scripts/dd_world.py tests/dd_worlds/root_views --ours release`.
Use the hidden-desktop launcher when running native worlds from an agent.

It checks whether a retained datum vars view keeps its owner alive, then checks
destruction after the helper frame ends. Both now report held=1/readable=1/released=1.
The additional counter, explicit deletion and bad-del cases also match. The former
runtime result was held=0/readable=0/released=1. Automated coverage is now in
`tests/probes_diff/varsroots`; findings are in `docs/MEMORY-ROOT-AUDIT.md`.

The database case checks that a prepared SELECT still yields row 1/value 17 after
dropping the ordinary database variable and returning from its creator. Weak
lookup still finds the wrapper on both engines. Both match on that case; it is
not proof that all database/native-connection lifetime cases are correct.

Generated outputs are ignored. No recorded native logs are committed.
