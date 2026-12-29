# Looking at the architecture again

Every feature changes what the foundations have to carry, so what was true of them when they were built has to be asked again. `just review` says how long ago that was.

**When.** After 60 commits or 30 days, whichever comes first. `just lint` says so then, and at twice that it doesn't pass. Also before building anything that a song file, a plugin or a script will see, which the same command lists when it has changed.

**How.** Three readers who have not built it, each with one question, side by side. None of them sees what the others or the builder think.

1. **What do we claim that isn't so?** For every row of [ARCHITECTURE.md](../ARCHITECTURE.md) that holds, name the test that would fail, and look for the case that breaks it.
2. **What does the roadmap do to it?** Take each feature that is coming through the real code. What has to change, and is that for ever?
3. **What has the industry learned since?** Formats, systems, other people's rewrites and regrets, from primary sources with their dates.

Then the builder reproduces the worst of it, with the settings that the program uses and not those of a test. The review goes in a file here, named by its date, that says `at commit` and which one. It has what was found, how each thing was established, what is decided and what comes first. The table in ARCHITECTURE.md and every sentence that is out of date are corrected in the same change.

A finding without a way to see it is an opinion. Say which it is.
