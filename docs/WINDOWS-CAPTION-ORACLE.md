# Windows caption translation oracle

The source sentence is independently authored: "Hello world, this is our shared
story, thank you for watching." The original preferred Spanish sentence remains
"Hola mundo, esta es nuestra historia compartida, gracias por mirar."

An explicitly reviewed equivalent is "Hola mundo, esta es nuestra historia
compartida, gracias por ver." In the viewing/video context, both final verbs
convey the source's watching. Cambridge's English-Spanish entries describe
[watch as mirar](https://dictionary.cambridge.org/dictionary/english-spanish/watch)
and [see/ver in the film/television viewing sense](https://dictionary.cambridge.org/us/dictionary/english-spanish/see).
This semantic justification, rather than agreement with a model prediction,
is the basis for accepting the second complete sentence.

Controlled runs of the same pinned int8 model produced the two forms under
different CPU dispatch configurations. Fixing MKL/AVX2 alone did not establish
cross-host byte repeatability: an Intel host still selected the second form.
The workflows therefore retain ordinary backend dispatch. This acceptance
tests correct translation, not identical decoder decisions across CPUs.

Both Python frozen qualification and the Rust production API harness use the
same explicit fixture alternatives. They still require a complete exact
sentence, Spanish language, unchanged cue IDs/times, and the independent speech
word-error/timestamp bounds. No fuzzy matching, arbitrary one-word allowance,
or runtime-derived expected value is used. Negative tests reject omissions,
negation, unrelated wording and altered metadata. Raw observations and CPU
diagnostics remain evidence; they do not modify the fixture. Any future
alternative requires a separate semantic review of the English source.
