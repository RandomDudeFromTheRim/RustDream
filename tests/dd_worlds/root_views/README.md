# Owner lifetime evidence

This is a standalone known-mismatch fixture, not a passing differential check.
Run `python tools/scripts/dd_world.py tests/dd_worlds/root_views --ours release`.
Use the hidden-desktop launcher when running native worlds from an agent.

It checks whether a retained datum vars view keeps its owner alive, then checks
destruction after the helper frame ends. DD reports held=1/readable=1/released=1;
the current runtime reports held=0/readable=0/released=1. The source findings and
required ownership-model change are in `docs/MEMORY-ROOT-AUDIT.md`.

The database case checks that a prepared SELECT still yields row 1/value 17 after
dropping the ordinary database variable. Both engines match on that case; it is
not proof that all database/native-connection lifetime cases are correct.

Generated outputs are ignored. No recorded native logs are committed.
