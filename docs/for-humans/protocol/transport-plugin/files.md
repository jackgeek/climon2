# A plugin's files

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code finds and checks the files (#2388, #2389, #2440), and `c2 plugin list` shows the result.**

A [transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) is
two files side by side: a program and a metadata file. This page says what they
are called, where they go and what they must pass before the host starts the
program. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## The name

A plugin's name is 1 to 32 characters of `a-z`, `0-9` and `-`, and starts with
a letter. `none` is never a name: it is the word for running without a plugin.

Four names are reserved for climon2's own plugins: `tailscale`, `devtunnel`,
`ngrok` and `ssh`. A later climon2 may reserve another, and a plugin of yours
with that name then no longer runs.

## The two files

| File | On Linux and macOS | On Windows |
|---|---|---|
| The program | `climon2-transport-<name>` | `climon2-transport-<name>.exe` |
| The [metadata file](metadata-file.md) | `climon2-transport-<name>.toml` | The same |

On Windows the program is only ever the `.exe`. A `.cmd`, `.bat`, `.com`,
`.ps1` or `.py` file is never a plugin, and climon2 does not try the endings in
`PATHEXT`. The name stays in lower case, but as Windows ignores the case of a
file's name, `Climon2-Transport-Foo.exe` is found for `foo`.

The program may be anything the operating system runs directly, a script with a
`#!` line included. On Windows a script needs the interpreters its metadata
file names, which comes with
[#2442](https://github.com/jackgeek/climon2/issues/2442).

## Where they go

Each name has one possible place. climon2 never looks on `PATH` or in the
working directory, and creates neither folder nor file.

| Name | Place |
|---|---|
| Any name that is not reserved | The `plugins` folder of the [climon2 home](../../../../GLOSSARY.md#installation), such as `~/.climon2/plugins/`. The user makes the folder and puts both files in it by hand. |
| A reserved name | The [version folder](../../../../GLOSSARY.md#installation) of the climon2 that runs. It is installed and upgraded with climon2. |

A file with a reserved name in the `plugins` folder never runs, and an extra
file in the version folder is never a plugin.

Installing a plugin does not turn it on. It runs only once the user names it,
in a setting, a flag or a [relay](../../../../GLOSSARY.md#monitor-links)'s saved record.

## The check before every start

The host makes these checks in order before every start, a
[restart](starting-and-stopping.md#a-crash-and-the-restart) included, and
remembers nothing between two of them. It repairs nothing.

The first two are described here as Linux and macOS make them.
[On Windows](#the-check-on-windows) they differ.

1. **The program.** It is a regular file that the user has permission to
   run. It is owned by the user or by root, and neither its group nor others
   may write to it. The same ownership and permissions hold for the folder it
   is in.
2. **The metadata file.** The same, without the permission to run it.
3. **What the metadata file says.** It can be read, and it states the role and
   end the plugin is wanted for.
4. **The [options file](options-file.md)**, when there is one, can be handed
   over whole.

A symbolic link is followed, through further links if it leads to one. The
file at the end, and that file's folder, must pass, and so must the folder
that holds each link on the way. The host then reads the metadata file and
starts the program at the place the links led to, which is the one it
checked, and does not follow the links a second time.

A plugin that fails a check is not started. It is shown as `Not loaded`, with
the [sentence for the fault](errors.md#why-a-plugin-is-not-loaded).

So install both files as the user who runs climon2, for example with the
permissions `755` for the program and the folder and `644` for the metadata
file.

The check keeps out a plugin that another user of the machine could have
replaced. It does not cover the folders above the plugin's own, the programs a
plugin starts, or a change made by the user or by root. It also comes before
the start and cannot bind what happens to a file after it: the host starts
the program by the path it checked, not from a file it holds open.

### The check on Windows

Windows says who may use a file with an owner and an **access list**, whose
entries each give an account or group some rights or deny them. The program, the
metadata file and the folder they are in must each pass:

- **It is no link.** A symbolic link, a junction, and a file that a cloud
  storage program such as OneDrive keeps in step are refused. None is followed.
- **It has a trusted owner:** the user, Administrators, SYSTEM or
  TrustedInstaller, which are Windows's own accounts for managing the machine.
- **Nobody else may change it.** No entry of its access list gives any other
  account more than read and execute. An entry that denies something is ignored,
  and one for `OWNER RIGHTS` is the owner's own.
- **It has an access list.** A drive formatted as FAT32 or exFAT keeps none, so
  a plugin there never passes.

Files put in the user's own profile, where the climon2 home is unless it was
moved, and climon2's own plugins where the installer puts them by default, pass
as they are. A folder made directly under `C:\` does not: every user who signs
in may change what is in it.

The sentence for a failure names the path and the account. climon2 changes
nothing, so either move the plugin, or take the account's rights away in the
file's **Properties**, under **Security**.

The limits are the same as on Linux and macOS: the folders above are not
checked, nor is a change made after the check or by an account named above.
[ADR 0028](../../../adr/0028-transport-plugins-are-separate-programs.md#windows)
says why the check is looser than that of files that hold secrets.

## Related

- `c2 plugin list` makes the first three checks for every plugin and shows the
  result: see the
  [commands guide](../../guide/commands.md#transport-plugins).
  `c2 plugin check` makes all four for one plugin, and then runs it.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios PLG-01 and PLG-03, and WPLG-01 and WPLG-02 on
  Windows.
