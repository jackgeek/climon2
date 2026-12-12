# Keeping a commented default configuration file current across upgrades: prior art

Findings for
[Survey how established tools keep a commented default configuration file current across upgrades (#966)](https://github.com/jackgeek/climon2/issues/966),
part of
[Chart the config registry and commented config.toml specification (#964)](https://github.com/jackgeek/climon2/issues/964).

climon2 wants a `config.toml` that lists every setting commented out at its
default, with a description above each, and wants each upgrade to bring that
file up to date in place: refresh its own commented lines and descriptions,
add new settings, never change a line the user uncommented or wrote, and
never remove a setting. This survey records how established tools handle a
default configuration file that the user also edits, what each must store
between releases, and how each fails. The last section lists the approaches
that fit climon2's two fixed rules and what each would need.

Sources are the projects' own manuals, man pages, policy documents, source
code and bug trackers, read on 2026-12-12 from each project's default branch
unless a version is named. Every claim carries a numbered source. Claims that
could not be traced to such a source are listed under
[Unverified](#unverified) and marked "(unverified)" or "(inference)" where
they appear.

## Summary

| Family | Examples | Stored between releases | How it knows the user changed something | When both sides changed |
| --- | --- | --- | --- | --- |
| Whole-file hash | dpkg conffiles, pacman, rpm | one hash of the file as last shipped | hash of the file on disk differs from the stored hash | never merges: prompt (dpkg), or leave the file and write the new one beside it (`.pacnew`, `.rpmnew`), or replace and save the old one (`.rpmsave`) |
| Whole-file hash, with history | ucf, Homebrew | a list of hashes (ucf) or copies (Homebrew) of every default ever shipped | the file matches none of them | prompt (ucf); write `*.default` beside it (Homebrew) |
| Three-way merge | FreeBSD `etcupdate`, `ucf --three-way`, `pacdiff -3` | a full copy of the default as last shipped | line diff between that copy and the file on disk | merge; conflicting hunks become conflict markers a person must resolve |
| Sample file, never updated | OpenSSH `sshd_config`, `postgresql.conf.sample`, Mercurial's sample `hgrc` | nothing | not applicable: the user's copy is written once and never touched again | not applicable |
| In-place rewrite of live settings | `git config`, Redis `CONFIG REWRITE`, `postconf -e`, `initdb` | nothing | not applicable: it edits only the one live setting it was asked to set, found by parsing | not applicable |
| In-place rewrite by round trip | `npm config set`, `kubeadm config migrate`, `containerd config migrate` | nothing | it does not: the file is parsed and written out again | comments are lost, or defaults are written into the file |
| Marker block | `conda init`, Ansible `blockinfile` | nothing: the markers are in the file | everything between the two marker lines is the tool's; everything else is the user's | the block is replaced whole |
| Exact text match | `rustup` shell profile line | nothing in the file; the program carries every text it ever wrote | a line is the tool's only if it equals one of those texts byte for byte | a line that differs at all is left alone |
| Separate machine-owned file | PostgreSQL `postgresql.auto.conf`, Grafana `defaults.ini`, systemd vendor file plus drop-ins, Cargo `credentials.toml` | nothing | the tool never writes the user's file, and the user is told not to write the tool's | cannot happen |
| Print on request | `rustfmt --print-config default`, `postconf -d`, `sshd -T`, `containerd config default`, `starship print-config --default` | nothing | not applicable: no file is written | cannot happen |

Five findings recur:

1. **No surveyed tool does what climon2 wants.** None refreshes its own
   commented lines inside a file the user has edited. The package managers
   stop at the whole file: once the user has changed one byte, the file is
   the user's and the new defaults go into a second file. The programs that
   ship a commented sample never touch the user's copy again. The tools
   that rewrite in place change live settings only.
2. **Telling the tool's text from the user's needs one of four things**: a
   stored hash or copy of what the tool last wrote, a marker in the file, a
   syntax rule that only the tool's lines follow, or a list in the program
   of every text it ever wrote. Tools that have none of these either refuse
   to touch a changed file or damage it.
3. **A comment cannot be tied to the setting it describes after the fact.**
   Git's maintainers wrote that doing so would need natural language
   processing [33], and Redis left comments above the wrong settings by
   reusing line positions [29].
4. **A commented sample drifts from the program unless a test compares
   them.** PostgreSQL's hand-run checker "has rotten over the years" and
   was replaced by a test [24]; Alacritty's generated file did not match
   its documented one [35].
5. **Changed defaults are handled apart from the file.** Postfix keeps the
   old defaults in force until the administrator raises one number in the
   file [51]. Nothing surveyed rewrites a user's values to fit new
   defaults.

## Package managers

All four decide per file, not per line. Each stores one fact about the file
as it was last shipped and compares it with the file on disk.

### dpkg conffiles

dpkg stores the MD5 digest of each conffile "as it was included in the most
recent version of the package" [1]. On upgrade it computes two more digests,
of the file on disk and of the file in the new package, and compares all
three [1][3]. The decision is a two-by-two table in the source [3]:

| | Package did not change it | Package changed it |
| --- | --- | --- |
| **User did not edit** | keep | install the new file |
| **User edited** | keep | prompt, default keep |

When both changed, "the user is prompted about the problem and must resolve
the differences themselves" [1]. The choices can be forced without a prompt:
`--force-confold` keeps the user's file, `--force-confnew` installs the
package's, `--force-confdef` takes the default action [4]. dpkg never merges.

Two rules matter for climon2:

- **A deleted file stays deleted.** dpkg "will not replace a conffile that
  was removed by the user", because "with some programs a missing file
  produces an effect hard or impossible to achieve in another way" [1].
  `--force-confmiss` overrides this and is described as "dangerous, since it
  means not preserving a change (removing) made to the file" [4].
- **A file the package stops shipping is not removed.** dpkg "will not
  automatically remove a conffile [...] if it is not present in the newer
  version", because it may have been dropped by accident and "users wouldn't
  want their changes thrown away" [5]. Policy asks packages to remove
  obsolete conffiles only when they have no local changes [2].

**Stored:** one MD5 per conffile, in dpkg's status database [1][3].

**How it fails:**

- Any edit, even to a comment, makes the file "user edited", and from then
  on every changed default produces a prompt. A request for dpkg to offer a
  merge instead was filed in 1999, has twelve duplicates merged into it, and
  is still open [6]. dpkg stores a digest of the old default, not the
  file [1], so it has nothing to merge from; the 1999 report itself notes
  an earlier one that "claims that dpkg doesn't keep the whole config file
  around" [6].
- A program that writes to its own conffile makes dpkg treat the file as
  user-edited. Policy forbids this: a conffile "must not be modified by the
  maintainer scripts during installation (or at any other time)" [2], and
  doing it "will lead to dpkg giving the user confusing and possibly
  dangerous options for conffile update" [1]. Mixing a shipped file with a
  script-edited one is called the way "madness" lies: "dpkg will ask about
  overwriting the file every time the package is upgraded" [2].

### ucf

ucf gives the same three-way decision to files that a package's scripts
generate instead of shipping [7]. It adds two things dpkg lacks:

- **A history of hashes.** The package may supply the MD5 of every version
  of the file it ever published (`<file>.md5sum` or a `<file>.md5sum.d`
  directory). A file on disk that matches any of them is known to be
  unmodified, so it can be replaced without a question even when ucf has no
  record of installing it. This is how a file that never had ucf's
  protection is brought under it. "If none of the historical md5sums match,
  we are almost certain that either the historical record of md5sums is not
  complete, or the user has changed the configuration file" [7].
- **An optional three-way merge.** With `--three-way`, ucf stashes a copy of
  the maintainer's file in a cache when the file is registered and runs
  `diff3` at the next upgrade. The merge is offered to the user, who may
  preview it; it is not applied silently [7].

Debian's OpenSSH package uses exactly this for `sshd_config`: its
`postinst` calls `ucf --three-way` with a `--sum-file` of historical
hashes [8].

**Stored:** `/var/lib/ucf/hashfile` (one hash per managed file), the cache
copy for `--three-way`, and the historical hash list shipped in the
package [7].

**How it fails:** the stored state can outlive the file. If a package is
purged without `ucf --purge`, "the real configuration file is removed, but
it remains in the hash file; and on reinstall no action is taken, since the
md5sum of the new file matches that in the hashfile" [7]: the file is never
written again.

### pacman

pacman "uses the same logic as rpm" and compares "three MD5 hashes [...] one
for the original file installed, one for the new file that is about to be
installed, and one for the actual file existing on the file system" [9]:

| original | current | new | Action |
| --- | --- | --- | --- |
| X | X | X | install the new file |
| X | X | Y | install the new file |
| X | Y | X | leave the current file |
| X | Y | Y | install the new file |
| X | Y | Z | install the new file as `.pacnew` and warn; "the user must then manually merge any necessary changes" |
| none | Y | Z | the same: `.pacnew` and a warning |

The last row is the case of a file pacman never installed: with no
original to compare, any existing file is treated as the user's [9]. On
removal, a file marked for backup is renamed to `.pacsave` [9].

`pacdiff`, a separate tool, lists the `.pacnew` files and can do a
three-way merge with `-3`, "if the base package is available in the cache",
falling back to a two-way diff otherwise [10].

**Stored:** the MD5 of each backup file as installed, in the local package
database [9]. The pristine copy needed for a merge is not stored; it is
found in the package cache if the old package happens to still be
there [10].

**How it fails:** the merge is left to the user, and nothing forces it. The
current file keeps running with the old content. Arch has to remind users
in its news: "Remember to merge the .pacnew files to apply the new
default" [11].

### rpm

rpm compares the digest recorded for the old package's file, the digest of
the file on disk, and the digest of the new package's file [13]. The order
of the checks in `rpmfilesDecideFate` is [13]:

1. Disk equals new: nothing to do but update metadata.
2. Disk equals old (the user did not edit): replace with the new file.
3. Old equals new (the package did not change it): leave the user's file.
4. Otherwise both changed, and the file's flag decides. Plain `%config`:
   the user's file is renamed to `.rpmsave` and the new file takes its
   place. `%config(noreplace)`: the user's file stays and the new file is
   written as `.rpmnew` [12][13].

**Stored:** the digest of every packaged file, in the rpm database [13].

**How it fails:** each flag fails in its own direction. Plain `%config`
replaces the configuration the user wrote, so Fedora's guidelines tell
packagers to "think hard before overwriting local changes" and to use
`noreplace` "unless your best, educated guess is that doing so will break
things" [14]. `noreplace` leaves an old file in force, and the guidelines
name the case where that is wrong: "a package's configuration file changes
so that the new package revision wouldn't work with the config file from the
previous package revision" [14].

### Others in the same family

- **Homebrew** keeps the older default as a file, not a hash. When a bottle
  installs a file into `etc` and one is already there, Homebrew looks in
  the other installed versions of the formula for the default they shipped.
  "If the live config still matches an older bottled default, replace it so
  untouched configs advance on upgrade. Modified configs still receive the
  new default as `*.default`" [15].
- **Gentoo `dispatch-conf`** prompts for each changed file, archives every
  replaced file as a patch or in RCS for rollback, and has three switches
  for replacing without a question: "files that the user hasn't modified",
  "files comprising only whitespace and/or comments", and "files comprising
  only CVS interpolations (e.g. Header or Id)" [16]. The last shows that a
  version stamp inside the file is itself a difference that needs special
  handling.
- **FreeBSD `etcupdate`** is the one tool surveyed that merges
  automatically. It "keeps copies of the current and previous versions of
  files that it manages" in two trees and does "a three-way merge of
  changes made to these files against the local versions". A file that
  merges cleanly is updated without a question. One that does not is saved
  "with conflict markers [...] for future resolution", and etcupdate "will
  not perform a new merge until all conflicts from an earlier merge are
  resolved" [17]. A removed file "will be removed from the destination
  directory only if it does not have any local modifications" [17].

  It needs a starting point. A system that has never run it must be
  bootstrapped from "a source tree that matches the currently installed
  world", and the man page lists as a bug that bootstrapping "often results
  in gratuitous diffs [...] that cause conflicts in the first merge". It
  also lists: "There is no way to easily automate conflict resolution for
  specific files" [17].

## Programs that ship a commented sample of their defaults

### OpenSSH `sshd_config`

The file states its own rule: "The strategy used for options in the default
sshd_config shipped with OpenSSH is to specify options with their default
value where possible, but leave them commented. Uncommented options override
the default value" [18]. A commented default looks like `#Port 22`, with no
space after the `#` [18].

Nothing in OpenSSH updates the user's copy. `make install` writes the file
only if it is absent and otherwise prints "sshd_config already exists,
install will not overwrite" [19]. Updating it is left to whoever packages
OpenSSH; Debian uses ucf, as above [8].

**How it fails:** the commented defaults in an installed file are a record
of the release that wrote it. OpenSSH 7.0 changed the `PermitRootLogin`
default from `yes` to `prohibit-password` [20]; a file installed before that
still reads `#PermitRootLogin yes` and nothing corrects it (inference from
[19] and [20]). The effective values come from the program on request, not
from the file: `sshd -T` and `sshd -G` "output the effective configuration
to stdout" [21].

### PostgreSQL `postgresql.conf.sample`

The sample lists every parameter commented out at its default, and says so
in its header: "The commented-out settings shown in this file represent the
default values" [22]. It uses a strict line form: a setting is
`#name = value` with no space after the `#`, and prose comments start with
`# ` [22][24].

Three things are worth copying or avoiding:

- **A test ties the sample to the program.** It reads the sample with the
  pattern `^#([_[:alnum:]]+) = .*`, lists every parameter the server knows,
  and fails if a parameter is missing from the sample, if the sample names
  one the server does not have, or if a line starts with neither `#` nor
  whitespace [24]. The test was added because the hand-run script it
  replaced "has never been run automatically, and has rotten over the
  years" [24].
- **`initdb` writes the user's file once, by line matching.** It reads the
  sample and, for each value it must set, finds the line that assigns that
  name, "possibly-commented-out", replaces it with a live line, and keeps
  the trailing comment and its column. "We assume there's at most one
  matching assignment. If we find no match, append a new line" [23]. This
  is done only when the data directory is created.
- **Nothing updates the file afterwards.** A major upgrade with
  `pg_upgrade` starts from a new data directory with a new file, and the
  manual tells the administrator to carry settings across by hand: "It
  might also be necessary to adjust other configuration files in the new
  cluster to match the old cluster, e.g., `postgresql.conf`" [25].

When PostgreSQL needed to write settings itself, it did not edit this file.
`ALTER SYSTEM` writes to `postgresql.auto.conf`, a second file that "has the
same format as `postgresql.conf` but is intended to be edited automatically,
not manually", is read whenever the main file is, and overrides it [26]. Its
first lines are "# Do not edit this file manually!" and "# It will be
overwritten by the ALTER SYSTEM command." [23]. `ALTER SYSTEM` removes
"duplicate settings and/or comments" when it rewrites that file [26].

### Others

- **Redis** ships a commented `redis.conf` and can rewrite the user's copy
  on command. See [Redis `CONFIG REWRITE`](#redis-config-rewrite) below.
- **Mercurial** writes a sample `hgrc`, mostly comments, only when the user
  runs the edit command and no configuration file exists yet [31]. It never
  updates one that exists [31].
- **Git** ships no sample file. Its manual lists the files it reads and the
  variables it knows [32]; `git config` edits one setting at a time, as
  described below.
- **Alacritty** stopped generating a configuration file in 0.4.0: "Config is
  not generated anymore, please consider distributing the alacritty.yml as
  documentation" [34]. The reasons given in the issue behind that change:
  the program works without a file; "users don't expect alacritty to
  generate configuration file for them"; many of the issues filed were
  about a default file
  obtained from the wrong version; and "advertising default config is bad
  for migration" [34]. An earlier report had shown the generated file and
  the documented one disagreeing [35]. In the same discussion a maintainer
  gave the case for commented defaults, "it makes it very obvious which
  configuration options have been changed by the user, so migrating to a
  new config is a little easier", and its cost: "we cannot make sure the
  config is correct anymore by parsing it and checking it against the
  default" [34].
- **systemd** ships each main configuration file (for example
  `journald.conf`) with "commented out entries showing the defaults as a
  guide to the administrator", and recommends not editing it: "using
  drop-ins for local configuration is recommended over modifications to the
  main configuration file" [36]. Since version 256 the main file is also
  looked for under `/usr/lib/`, which is where packages are told to install
  their files, with `/etc/` "reserved for the local administrator"
  [36][37].
- **Grafana** keeps the defaults in `defaults.ini` ("Don't change this
  file") and the user's settings in a second file. It also ships
  `sample.ini`, which "contains all the settings commented out", to be
  copied once [38].
- **npm** builds a commented list of defaults only for the length of one
  edit. `npm config edit` saves the user's settings, writes them sorted at
  the top of the file, and appends every default as a `; key = value`
  comment under the line "all available options shown below with default
  values". The save at the start "removes all the comments from the last
  time we edited it" [39]. The user's own comments go with them.

## Tools that rewrite a user's file in place

### `git config`

`git config` changes one setting and keeps the rest of the file byte for
byte. It locks the file, parses it "to find the position on the key/value
pair to replace", writes "the part before the match", "then the changed part
and the rest", and renames the result over the original [32]. It knows
nothing about which lines it wrote before; it finds the setting by parsing.

Its history shows the limit of that. Removing the last setting of a section
used to leave an empty section header, and adding a setting later created a
second header instead of reusing the first [33]. The fix removes the header
only when there are no comments in or around the section, and the commit
message explains why it cannot do more. Given a section with comments about
the section and about its entries, "the ideal thing [...] would be to leave
only the first line behind, because all the other comments are now obsolete.
However, this is unfeasible, short of adding a complete Natural Language
Processing module to Git" [33]. So Git leaves "the now-empty section
(including those comments, even ones about the now-deleted entry)" [33].

### Redis `CONFIG REWRITE`

`CONFIG REWRITE` makes the file match the running server. The documented
rules [27]:

- "Comments and the overall structure of the original redis.conf are
  preserved as much as possible."
- An option already in the file "will be rewritten at the same position
  (line number)".
- An option not in the file and at its default "is not added".
- An option not in the file and not at its default "is appended at the end
  of the file".
- "Non used lines are blanked."

In the source, every line that starts with `#` is copied through untouched,
so commented defaults are never read or refreshed. New lines are appended
under a marker comment, `# Generated by CONFIG REWRITE`, which is written
once: the reader looks for that exact line and does not add a second [28].
A line it cannot parse is turned into a comment prefixed `# ???` [28].

**Stored:** nothing outside the file. The marker is the only record.

**How it fails:**

- **Positions outlive meanings.** Reusing line numbers put new settings
  under comments written for others. A user's file with
  "# assume master is down after being unresponsive for 20s" above the
  matching setting came back with that comment above
  `sentinel deny-scripts-reconfig yes`; in the reporter's words, "it kept
  comments position unchanged, while modifying some other lines" [29].
- **The rewrite did not know where a value came from.** It copied settings
  from included files and from the command line into the main file. A
  packaged Redis whose modules were loaded from included files ended with
  `loadmodule` lines in `redis.conf` under the marker: "Then the
  configuration file is broken, service cannot be restarted" [30]. The
  fix, which the source still calls experimental and puts behind an option
  [28], makes the rewrite compare against what the file itself set, so
  that it can "avoid rewriting any configuration whose effective value has
  not changed" [30].
- It changes the user's text: an unparsable line is commented out [28].

### Postfix `postconf` and `postfix upgrade-configuration`

`postconf -e` edits `main.cf` to set a parameter, `postconf -#` comments a
parameter out "so that those parameters revert to their default values", and
`postconf -X` removes one; "in all cases the file is copied to a temporary
file then renamed into place" [50]. On upgrade,
`postfix upgrade-configuration` updates `main.cf` and `master.cf` "with
information that Postfix needs in order to run: add or update services, and
add or update configuration parameter settings" [50]. How it chooses what to
add was not read in the source (unverified).

### Round trips: npm, kubeadm, containerd

These parse the file into values and write the values out, so anything that
is not a value is lost or invented.

- `npm config set` ends with the same save call as `npm config edit`, whose
  source says the save "removes all the comments" [39].
- `kubeadm config migrate` reads an old-version file and writes a new one to
  standard output or to a second file, not in place. The object is "read,
  deserialized, defaulted, converted, validated, and re-serialized" [47],
  so the output carries every default as a live value.
- `containerd config migrate` starts from the default configuration, loads
  the user's file over it and prints the result [48]. A user reported that
  it "fills in default config values rather than just showing the
  transformation of an on-disk config file", so that someone migrating
  "either will need to manually diff or will end up with a very verbose
  on-disk config file" [48]. The source carries a note to the same effect:
  "This should not output fields that were not set in the current
  configuration" [48]. Once defaults are live values in the file, a later
  change of default no longer reaches that user (inference).

### Rewrites that mark what they could not decide: Terraform

`terraform 0.12upgrade` rewrote configuration files in place, on command,
after a confirmation. Where it could not decide, "it will instead add a
comment to the configuration for user review. All such comments contain the
string `TF-UPGRADE-TODO` to make them easy to find" [46]. It also
reformatted the whole file, recommended running only "in a clean version
control work tree", and warned that "some of the transformations made by
this command are not idempotent, so re-running against the same module may
change the meanings of some expressions" [46]. It guarded against a second
run with a heuristic that detects an already-upgraded file [46].

### Format-preserving editors: crudini and `toml_edit`

- **crudini** sets, reads and deletes values in INI files from the command
  line [40]. It does not handle commented defaults: its to-do list has, as
  unimplemented, "support --set,--merge of #commented name=value", with a
  sketch of options to "add new item under comment" [40]. So today a new
  value is not placed next to its commented default (inference from [40]).
- **`toml_edit`** is the Rust crate Cargo depends on for editing TOML [42].
  It parses and modifies a document "while preserving comments, spaces and
  relative order of items"; an unmodified document prints back
  identically [41]. It does not preserve the order of dotted keys or the
  lack of a trailing newline [41]. Comments are held as the "prefix and
  suffix" text of the item next to them [41], so a commented-out setting is
  not a setting to the parser: it is text attached to whatever live item
  follows (inference from [41]).

### Marker blocks: `conda init` and Ansible `blockinfile`

Both own a region of a file that otherwise belongs to the user, and find it
again by two marker lines.

- `conda init` writes its shell setup between `# >>> conda initialize >>>`
  and `# <<< conda initialize <<<`, with a second line inside saying
  "!! Contents within this block are managed by 'conda init' !!". On a
  later run it finds the block with a pattern anchored on those two lines
  and replaces it; if the opening marker is not in the file, it appends a
  new block [44]. It also uses a per-line marker: when it disables a line
  the user had written for an older conda, it comments the line out and
  appends "# commented out by conda initialize", and it finds that text
  again to restore the line when the setup is reversed [44].
- Ansible's `blockinfile` uses `# BEGIN ANSIBLE MANAGED BLOCK` and
  `# END ANSIBLE MANAGED BLOCK` by default. Its documentation lists the
  failures: a marker without the begin/end word "may result in the block
  being repeatedly inserted on subsequent playbook runs", and two blocks in
  one file need distinct markers or one overwrites the other [45].

**Stored:** nothing; the markers are the state.

**How it fails:** a marker that cannot be matched means "the block being
repeatedly inserted on subsequent playbook runs" [45]; a marker line the
user has edited or deleted has the same effect (inference from [44] and
[45]). Anything the user changes inside the block is replaced at the next
run [44].

### Exact text match: `rustup` and shell profiles

`rustup` adds one line to the user's shell profile to source its environment
file, and must find that line again to avoid adding it twice and to remove
it on uninstall. It uses no marker. It skips a file whose content already
contains the exact line, and removes "the first exact line matching" it
[43]. Because the text of that line changed between releases, the program
also carries the older forms and removes those: the `export PATH=...` line
written before 1.23, and the `source` form that 1.23 "accidentally used"
[43].

**Stored:** nothing in the user's file or beside it; the history of texts
is in the program.

**How it fails:** a line the user has changed in any way, even spacing, is
no longer recognised. The source marks this: "FIXME: This is whitespace
sensitive where it should not be" [43].

### Separate machine-owned files

Several tools avoid the question by never writing a file the user edits.

- PostgreSQL `postgresql.auto.conf`, described above [26].
- Cargo: `cargo login` saves the token in `credentials.toml`, a file apart
  from `config.toml` [42]. `cargo vendor` needs a `config.toml` change and
  does not make it: the configuration "would be printed to stdout" and "you
  will need to add or redirect it to your Cargo configuration file" [42].
- `rustup` keeps its own state in `settings.toml`, whose schema "is not part
  of the public interface for rustup - the rustup CLI should be used to
  query and set settings" [43].
- systemd's drop-in directories give the administrator files of their own
  that override the vendor's file, so the vendor's file can be replaced at
  every upgrade [36].

**How it fails:** the user must look in two places, and the tool-owned file
is still a file a person can edit. PostgreSQL's manual warns that a
concurrent `ALTER SYSTEM` "could overwrite such changes" made to
`postgresql.auto.conf` by hand or by another tool [26].

## Tools that print defaults on request instead of writing a file

| Tool | Command | What the project says |
| --- | --- | --- |
| rustfmt | `rustfmt --print-config default rustfmt.toml` | "You can generate a file containing the default configuration [...] and customize as needed" [49]. The defaults are also listed per option in `Configurations.md` [49]. No reason for not writing a file is given. |
| Postfix | `postconf -d` prints defaults; `postconf -n` prints only what `main.cf` sets | The man page gives the one-liner to "show settings that differ from built-in defaults only" [50]. |
| OpenSSH | `sshd -T`, `sshd -G` | "Check the validity of the configuration file, output the effective configuration to stdout" [21]. |
| containerd | `containerd config default` | "The default configuration can be generated via `containerd config default > /etc/containerd/config.toml`" [48]. |
| starship | `starship print-config --default` | "Print the default instead of the computed config" [52]. The setup guide has the user create an empty `starship.toml` [52]. |
| Helix | none; defaults are in the manual | "To override global configuration parameters, create a `config.toml` file" [53]. No file is created for the user, and no reason is given. |
| Alacritty | none; defaults are in the manual | Reasons quoted above [34]. |
| npm | `npm config list -l` | "Use `-l` to also show defaults" [39]. |

Only Alacritty states its reasons [34]. They are: the program needs no file
to run; users did not expect a file to appear; a default file ties the user
to the version that wrote it; and support requests kept involving default
files from the wrong version.

Printing into a file has its own failure, shown by containerd: the printed
defaults become the user's live values, and the file no longer follows the
program's defaults (inference from [48]).

## Changed defaults

One tool has a designed answer to "the default changed and the user's file
was written for the old one". Postfix 3.0 added `compatibility_level` to
`main.cf`. A file without it, or with a lower number than the program's, runs
"with backwards-compatible default settings after an upgrade", and Postfix
logs a message each time an old default actually decides something:
"using backwards-compatible default setting name=value" [51]. The
administrator then either makes that old value permanent with
`postconf name=value`, or accepts the new default, and finally raises the
level with `postconf compatibility_level=N` [51].

This needs one live line in the user's file that records which generation of
defaults the file was written against, and it needs the program to keep the
old defaults in its code [51].

## What fits climon2's rules

The rules are: never change a line the user uncommented or wrote, and never
remove a setting. The outcome wanted is a file whose commented defaults and
descriptions are current after each upgrade. This section lists what the
prior art offers for each part and what climon2 would have to provide. It
records options; the decisions belong to the map.

### Approaches that fit the rules and reach the outcome

**1. Recognise the tool's own lines by exact text, with the history in the
program (rustup [43], ucf's hash history [7], Homebrew's older defaults
[15]).** A line is climon2's only if it equals a line climon2 has shipped
for that setting, byte for byte. Anything else is the user's and is left
alone.

- Needs: for every setting, every default-value line and every description
  text ever shipped, or their hashes, kept in the registry for good. A
  fixed way of writing a line, so the same value always prints the same.
  Nothing stored in the climon2 home.
- Works on a file climon2 has no record of writing, and on a file copied
  from another machine, which is why ucf uses a hash history to adopt files
  it did not install [7].
- Fails when: the user changes a commented line in any way, including
  spacing [43]; that line is then never refreshed, which is safe but stale.
  A user who writes a comment identical to an old default line has it
  treated as climon2's.

**2. Recognise the tool's own lines by a syntax rule only it follows
(PostgreSQL [22][24], OpenSSH [18]).** PostgreSQL and OpenSSH write a
commented setting as `#name` with no space, and prose as `# text`. The
PostgreSQL test parses the sample by that rule alone [24].

- Needs: a rule stated in the file's header, for example one prefix for a
  commented setting and another for a description, and a registry that maps
  a name to its current line. Nothing stored.
- Fails when: the user follows the same rule. A user who comments out their
  own value by putting `#` in front of it has written a line that looks
  like a commented default, and a refresh would replace their value with
  the default. That breaks the first rule unless it is combined with
  approach 1. `initdb` accepts this because it runs once on a fresh file
  [23].
- Description comments need the same treatment. Without a way to tell a
  description from a user's comment, the updater meets the problem Git
  declined to solve [33] and Redis got wrong [29].

**3. A marker block (conda [44], Ansible [45]).** Everything between two
marker lines is climon2's and is regenerated; the user's live settings sit
outside it.

- Needs: two marker lines, and a statement inside the block that it is
  managed. Nothing stored.
- Fails when: a marker is edited or removed (the block is duplicated [45]),
  or the user uncomments a line inside the block (the next run replaces it
  [44]). The second failure breaks the first rule, so the block could only
  hold reference text that the user is told to copy out, not uncomment in
  place.
- TOML adds a constraint that shell profiles do not have: a table "cannot
  be defined more than once", and a key belongs to the table whose header
  precedes it, "until the next header or EOF" [54]. A commented setting
  that the user uncomments takes effect under whatever header is above it
  (inference from [54]). The same applies to any setting appended at the
  end of a file, as Redis and `initdb` append [23][28].

**4. Three-way merge against a stored copy (etcupdate [17], ucf
`--three-way` [7]).** Keep the full text of the template as last written,
and at upgrade apply the difference between that and the new template to
the user's file.

- Needs: a copy of the last-written template stored in the climon2 home
  beside the file, replaced at each upgrade. A policy for a hunk that
  conflicts; under climon2's rules the only choice is to keep the user's
  lines and skip that hunk, since etcupdate's answer, conflict markers and
  a refusal to merge again until a person resolves them [17], is not
  available to an unattended upgrade.
- Fails when: the stored copy is missing or does not match what the file
  was made from. etcupdate cannot run without bootstrapping and reports
  "gratuitous diffs" on the first merge [17]; pacdiff falls back to a
  two-way diff [10]; dpkg has not offered a merge in over 25 years for want
  of the copy [6]. A line-based merge also knows nothing of TOML: it treats
  a moved line as a deletion and an insertion.

Approaches 1 and 2 are per line; approach 4 is per hunk. Approach 1 is the
only one that needs no state in the home and still cannot mistake a user's
line for its own unless the two are identical.

### Approaches that fit the rules but do not reach the outcome

These are the fallbacks for a file that the updater cannot safely treat as
its own, such as a hand-written `config.toml`.

**5. Whole-file hash (dpkg [1], pacman [9], rpm [13]).** Replace the file
when it is byte-identical to something climon2 wrote; otherwise do not
touch it.

- Needs: the hash of the file as last written, stored in the home, or the
  hash of every template ever shipped, kept in the program [7].
- Useful as the first check: a file the user never edited can be replaced
  whole, with no line matching at all [9][15].
- Fails when: the user has changed one byte. From then on the file is never
  updated, which is what the package managers do and what climon2 wants to
  improve on.

**6. A second file beside the user's (`.pacnew` [9], `.rpmnew` [12],
Homebrew's `.default` [15], Grafana's `sample.ini` [38]).** Write the
current commented template to another name and leave `config.toml` alone.

- Needs: nothing stored. The second file is climon2's and is overwritten
  at every upgrade.
- Fails when: the user is expected to merge and does not [11]. It never
  changes a user's line and never removes a setting.

**7. Print on request (rustfmt [49], Postfix [50], containerd [48],
starship [52]).** A command that prints the current commented template, or
the effective settings.

- Needs: nothing stored.
- Cannot go stale and cannot damage a file. It complements any of the
  above: `sshd -T` exists because the file is not a reliable statement of
  the defaults in force [21].

### Approaches that break the rules

- **Round trip through a parser and serialiser** (npm [39], kubeadm [47],
  containerd [48]): loses comments or writes defaults as live values.
- **Position-based rewrite** (Redis [28][29]): leaves comments describing
  the wrong setting.
- **Replace and save the old file** (plain rpm `%config` [12][14]): the
  user's values stop applying until they merge them back.
- **Removing what looks obsolete**: dpkg and etcupdate remove a file only
  when it has no local changes [5][17], and Git will not remove a comment
  it cannot attribute [33]. Under climon2's rule nothing is removed, and a
  retired setting's line stays.

### Supporting practices seen in the prior art

- **Test the template against the registry** on every build, as PostgreSQL
  does [24], so the file cannot drift from the program as Alacritty's did
  [35].
- **Respect a deleted file and a deleted line.** dpkg and ucf do not
  recreate a file the user removed [1][7]. The line-level equivalent, a
  commented default the user deleted on purpose, has no prior art in this
  survey; under approach 1 it would be added again as if new, and only a
  stored record of what was written before (approach 4) can tell "deleted
  by the user" from "new in this release" (inference).
- **Write through a temporary file and a rename**, under a lock, as Git and
  Postfix do [32][50].
- **Record which generation of defaults a file was written against**, as
  Postfix does [51], if a changed default must not silently alter behaviour
  for a user whose other values were chosen to fit the old one.

## Unverified

- The staleness of commented defaults in an installed `sshd_config` (the
  `#PermitRootLogin yes` example) is an inference from the install rule
  [19] and the release notes [20]. No bug report stating it was found.
- How `postfix upgrade-configuration` decides what to add to `main.cf` was
  not read in the Postfix source; only the man page sentence is cited [50].
- That `kubeadm config migrate` loses comments is not stated in its
  documentation. The documentation says only that the object is
  deserialised and re-serialised [47].
- That crudini does not place a new value beside its commented default is
  an inference from its to-do list [40]; it was not run.
- That an edited marker line makes Ansible or conda insert a second block
  is an inference from the documented behaviour for unmatched markers
  [44][45].
- That a file made with `containerd config default` stops following later
  defaults is an inference from the fact that the command prints every
  default as a live value [48].
- That `toml_edit` attaches a commented-out setting to the next live item is
  an inference from its description of comments as prefix and suffix text
  [41]; it was not tested.
- The TOML consequences drawn in approach 3 (an uncommented line landing in
  the table above it) are inferences from the specification [54].
- The "deleted line" observation under supporting practices is an
  inference; no surveyed tool tracks deleted lines.
- Mercurial's sample text was read on the development repository's default
  branch and may differ from the latest release [31].
- rustfmt, Helix and starship give no stated reason for not writing a
  default file. None was found in the documents read [49][52][53]; their
  issue trackers were not searched.
- No npm issue complaining of lost comments was confirmed. The behaviour is
  cited from the source comment alone [39].
- dpkg's source was read from its maintainer's GitHub mirror, because the
  canonical host refused automated requests.
- `alacritty migrate` was not examined for what it does to comments.
- Homebrew's rule was read in source only [15]; its user documentation was
  not checked.
- Candidates from the ticket that were not examined: `terraform
  0.13upgrade` beyond its summary, and Cargo writing `config.toml` itself
  (no command that does so was found; `cargo vendor` prints instead [42]).

## Sources

1. Debian Policy Manual 4.7.4.1, appendix "Configuration file handling
   (from old Packaging Manual)", section 5.1.
   <https://www.debian.org/doc/debian-policy/ap-pkg-conffiles.html>
2. Debian Policy Manual 4.7.4.1, section 10.7.3 "Behavior" and footnote 11.
   <https://www.debian.org/doc/debian-policy/ch-files.html#behavior>
3. dpkg, `src/main/configure.c`: the `conffoptcells` table (lines 80-84)
   and the hash comparison in `deferred_configure_conffile` (lines
   431-470). Canonical:
   <https://git.dpkg.org/cgit/dpkg/dpkg.git/tree/src/main/configure.c>;
   read from <https://github.com/guillemj/dpkg/blob/main/src/main/configure.c>
4. dpkg(1), `--force-things`: `confmiss`, `confnew`, `confold`, `confdef`,
   `confask`. <https://manpages.debian.org/unstable/dpkg/dpkg.1.en.html>
5. dpkg-maintscript-helper(1), "CONFFILE RELATED TASKS".
   <https://manpages.debian.org/unstable/dpkg/dpkg-maintscript-helper.1.en.html>
6. Debian bug #32877, "[CONFFILE] Cleverer conffile merge", filed
   1999-02-04, severity wishlist, merged with twelve other reports, not
   closed. <https://bugs.debian.org/cgi-bin/bugreport.cgi?bug=32877>
7. ucf(1): DESCRIPTION, `--purge`, `--three-way`, `--sum-file`, USAGE,
   FILES. <https://manpages.debian.org/unstable/ucf/ucf.1.en.html>
8. Debian `openssh` packaging, `debian/openssh-server.postinst`, lines
   89-102.
   <https://salsa.debian.org/ssh-team/openssh/-/blob/master/debian/openssh-server.postinst>
9. pacman(8) 7.1.0, "HANDLING CONFIG FILES", and `-R` / `--nosave` for
   `.pacsave`. <https://man.archlinux.org/man/pacman.8#HANDLING_CONFIG_FILES>
10. pacdiff(8), pacman-contrib: `-3`, `-c`, `MERGEPROG`.
    <https://man.archlinux.org/man/pacdiff.8>
11. Arch Linux news, "Manual intervention for pacman 7.0.0 and local
    repositories required", 2024-09-14.
    <https://archlinux.org/news/manual-intervention-for-pacman-700-and-local-repositories-required/>
12. rpm-spec(5), `%config` under "FILES" directives.
    <https://github.com/rpm-software-management/rpm/blob/master/docs/man/rpm-spec.5.scd>
13. rpm, `lib/rpmfi.cc`, `rpmfilesDecideFate` (from line 1018), and
    `include/rpm/rpmfiles.h`, `rpmFileAction` (`FA_SAVE`, `FA_ALTNAME`,
    `FA_BACKUP`).
    <https://github.com/rpm-software-management/rpm/blob/master/lib/rpmfi.cc>
    and
    <https://github.com/rpm-software-management/rpm/blob/master/include/rpm/rpmfiles.h>
14. Fedora Packaging Guidelines, "Configuration Files".
    <https://docs.fedoraproject.org/en-US/packaging-guidelines/#_configuration_files>
15. Homebrew, `Library/Homebrew/install_renamed.rb`,
    `InstallRenamed.destination_for` (lines 53-81).
    <https://github.com/Homebrew/brew/blob/HEAD/Library/Homebrew/install_renamed.rb>
16. Gentoo Portage, dispatch-conf(1) and `cnf/dispatch-conf.conf`
    (`replace-cvs`, `replace-wscomments`, `replace-unmodified`).
    <https://github.com/gentoo/portage/blob/master/man/dispatch-conf.1>
    and
    <https://github.com/gentoo/portage/blob/master/cnf/dispatch-conf.conf>
17. FreeBSD etcupdate(8): DESCRIPTION, "Default Mode", "Bootstrapping",
    BUGS.
    <https://github.com/freebsd/freebsd-src/blob/main/usr.sbin/etcupdate/etcupdate.8>
18. OpenSSH portable, `sshd_config` revision 1.106, lines 1-16.
    <https://github.com/openssh/openssh-portable/blob/master/sshd_config>
19. OpenSSH portable, `Makefile.in`, install rule for `sshd_config` (lines
    477-481).
    <https://github.com/openssh/openssh-portable/blob/master/Makefile.in>
20. OpenSSH 7.0 release notes, "Potentially-incompatible Changes".
    <https://www.openssh.com/txt/release-7.0>
21. sshd(8), options `-G`, `-T`, `-t`.
    <https://github.com/openssh/openssh-portable/blob/master/sshd.8>
22. PostgreSQL, `src/backend/utils/misc/postgresql.conf.sample`, header.
    <https://github.com/postgres/postgres/blob/master/src/backend/utils/misc/postgresql.conf.sample>
23. PostgreSQL, `src/bin/initdb/initdb.c`: `replace_guc_value` (comment and
    body, lines 525-628) and the creation of `postgresql.auto.conf` (lines
    1446-1453).
    <https://github.com/postgres/postgres/blob/master/src/bin/initdb/initdb.c>
24. PostgreSQL, `src/test/modules/test_misc/t/003_check_guc.pl`, and the
    commit that added it, b0a55f4d (2022-02-09), "Add TAP test to automate
    the equivalent of check_guc".
    <https://github.com/postgres/postgres/blob/master/src/test/modules/test_misc/t/003_check_guc.pl>
    and
    <https://github.com/postgres/postgres/commit/b0a55f4d4ad58e4bc152f8c1696b4af46525e3f1>
25. PostgreSQL documentation, pg_upgrade, usage steps "Restore
    `pg_hba.conf`" and the standby upgrade steps.
    <https://www.postgresql.org/docs/current/pgupgrade.html>
26. PostgreSQL documentation, "Setting Parameters" (the
    `postgresql.auto.conf` paragraphs) and `ALTER SYSTEM`.
    <https://www.postgresql.org/docs/current/config-setting.html> and
    <https://www.postgresql.org/docs/current/sql-altersystem.html>
27. Redis command reference, `CONFIG REWRITE`.
    <https://github.com/redis/redis-doc/blob/master/commands/config-rewrite.md>
28. Redis, `src/config.c`: `REDIS_CONFIG_REWRITE_SIGNATURE` (line 1204),
    `rewriteConfigReadOldFile` (lines 1323-1400), `rewriteConfigRewriteLine`
    (lines 1452-1492), `rewriteConfig` (from line 2014).
    <https://github.com/redis/redis/blob/unstable/src/config.c>
29. Redis issue #5388, "Config rewrite, Sentinel and comments".
    <https://github.com/redis/redis/issues/5388>
30. Redis issue #14404, "[BUG] CONFIG REWRITE breaks configuration", and
    pull request #16009, "Make CONFIG REWRITE source-aware and compare file
    values". <https://github.com/redis/redis/issues/14404> and
    <https://github.com/redis/redis/pull/16009>
31. Mercurial, `mercurial/ui.py`, `samplehgrcs` (from line 161), and
    `mercurial/configuration/command.py`, lines 369-378.
    <https://foss.heptapod.net/mercurial/mercurial-devel/-/blob/branch/default/mercurial/ui.py>
32. Git, `Documentation/git-config.adoc` (FILES, `--comment`), and
    `config.c`, the comment above
    `repo_config_set_multivar_in_file_gently` (lines 3038-3050).
    <https://github.com/git/git/blob/master/Documentation/git-config.adoc>
    and <https://github.com/git/git/blob/master/config.c>
33. Git commit 22aedfcc, "git config --unset: remove empty sections (in the
    common case)", and the Git 2.18.0 release notes.
    <https://github.com/git/git/commit/22aedfccd0cfe7c8f09a990cf4777efc7f27bd2e>
    and
    <https://github.com/git/git/blob/master/Documentation/RelNotes/2.18.0.adoc>
34. Alacritty issue #2818 and pull request #2820, "Remove automatic config
    generation", and `CHANGELOG.md`, 0.4.0, "Packaging".
    <https://github.com/alacritty/alacritty/issues/2818>,
    <https://github.com/alacritty/alacritty/pull/2820> and
    <https://github.com/alacritty/alacritty/blob/master/CHANGELOG.md>
35. Alacritty issue #1027, "Auto-generated alacritty.yml doesn't match the
    default alacritty.yml in this repo".
    <https://github.com/alacritty/alacritty/issues/1027>
36. systemd, `man/standard-conf.xml`, "Configuration Directories and
    Precedence", included in journald.conf(5) and the other main
    configuration file pages.
    <https://github.com/systemd/systemd/blob/main/man/standard-conf.xml>
37. systemd `NEWS`, "CHANGES WITH 256", first item under "General Changes
    and New Features". <https://github.com/systemd/systemd/blob/main/NEWS>
38. Grafana documentation, "Configure Grafana", "Configuration file
    location".
    <https://github.com/grafana/grafana/blob/main/docs/sources/setup-grafana/configure-grafana/_index.md>
39. npm CLI, `lib/commands/config.js`, `edit` (lines 223-268), and the
    `npm config` manual page.
    <https://github.com/npm/cli/blob/latest/lib/commands/config.js> and
    <https://github.com/npm/cli/blob/latest/docs/lib/content/commands/npm-config.md>
40. crudini, `README.md` and `TODO`.
    <https://github.com/pixelb/crudini/blob/master/README.md> and
    <https://github.com/pixelb/crudini/blob/master/TODO>
41. `toml_edit`, `README.md` (description and "Limitations"), and
    `src/repr.rs`, `Decor`.
    <https://github.com/toml-rs/toml/blob/main/crates/toml_edit/README.md>
    and
    <https://github.com/toml-rs/toml/blob/main/crates/toml_edit/src/repr.rs>
42. Cargo: `Cargo.toml` (the `toml_edit` dependency), cargo-vendor(1) and
    cargo-login(1).
    <https://github.com/rust-lang/cargo/blob/master/Cargo.toml>,
    <https://github.com/rust-lang/cargo/blob/master/doc/man/cargo-vendor.md>
    and
    <https://github.com/rust-lang/cargo/blob/master/doc/man/cargo-login.md>
43. rustup: user guide, "Configuration", and
    `src/cli/self_update/unix.rs` (`add_to_path`, `remove_source_command`,
    `find_exact_line`, `remove_legacy_paths`).
    <https://github.com/rust-lang/rustup/blob/master/doc/user-guide/src/configuration.md>
    and
    <https://github.com/rust-lang/rustup/blob/master/src/cli/self_update/unix.rs>
44. conda, `conda/core/initialize.py`: `CONDA_INITIALIZE_RE_BLOCK` (lines
    93-97) and the block templates.
    <https://github.com/conda/conda/blob/main/conda/core/initialize.py>
45. Ansible, `ansible.builtin.blockinfile` module documentation (`marker`
    and notes).
    <https://github.com/ansible/ansible/blob/devel/lib/ansible/modules/blockinfile.py>
46. Terraform 0.12.31, "Command: 0.12upgrade".
    <https://github.com/hashicorp/terraform/blob/v0.12.31/website/docs/commands/0.12upgrade.html.markdown>
47. Kubernetes documentation, `kubeadm config migrate`.
    <https://github.com/kubernetes/website/blob/main/content/en/docs/reference/setup-tools/kubeadm/generated/kubeadm_config/kubeadm_config_migrate.md>
48. containerd: `docs/getting-started.md`, "Customizing containerd";
    `cmd/containerd/command/config.go` (`default`, `dump`, `migrate`);
    issue #11747.
    <https://github.com/containerd/containerd/blob/main/docs/getting-started.md>,
    <https://github.com/containerd/containerd/blob/main/cmd/containerd/command/config.go>
    and <https://github.com/containerd/containerd/issues/11747>
49. rustfmt, `README.md` ("Configuring Rustfmt" tips) and
    `Configurations.md`.
    <https://github.com/rust-lang/rustfmt/blob/master/README.md> and
    <https://github.com/rust-lang/rustfmt/blob/master/Configurations.md>
50. Postfix, postconf(1) (`-d`, `-e`, `-n`, `-X`, `-#`) and postfix(1)
    (`upgrade-configuration`). <https://www.postfix.org/postconf.1.html>
    and <https://www.postfix.org/postfix.1.html>
51. Postfix, "Backwards-Compatibility Safety Net" and postconf(5),
    `compatibility_level`.
    <https://www.postfix.org/COMPATIBILITY_README.html> and
    <https://www.postfix.org/postconf.5.html#compatibility_level>
52. starship, `src/main.rs` (`PrintConfig`), and the configuration guide.
    <https://github.com/starship/starship/blob/master/src/main.rs> and
    <https://github.com/starship/starship/blob/master/docs/config/README.md>
53. Helix, `book/src/configuration.md`.
    <https://github.com/helix-editor/helix/blob/master/book/src/configuration.md>
54. TOML 1.0.0 specification, "Keys" and "Table".
    <https://toml.io/en/v1.0.0#table>
