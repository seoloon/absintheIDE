# Running, debugging, terminal

## Tasks

Absinthe reads your project (Cargo, npm, pnpm, yarn, bun, uv…) and lists what it can run in the menu beside the run
button. Choose one, then `Shift+F10` runs it in a terminal and `Ctrl+F2` stops it.

*Save as configuration* keeps a task in the project, where you can change its command, its folder and its environment: see
*Configuration files*. A configuration that comes with a project you did not write asks before it runs for the first time,
and again each time it changes.

## Cargo

In a Rust project, the Cargo panel (*Cargo panel* in the palette) builds (`Ctrl+F9`), tests, formats and checks with
Clippy. Errors also go to *Problems*.

## Debugging

Click in the margin, or press `F9`, to set a breakpoint. Right-click the line to stop only when an expression is true. Then
`F5` starts debugging:

- **Node.js and Next.js** work right away: open a script and press `F5`.
- **Rust and native code** need the *codelldb* module: *Settings › Modules › Install*.

While the program is stopped, the *Run and debug* panel shows the call stack and the variables, and the debug console
evaluates expressions. `F10` steps over, `F11` into, `Shift+F11` out, `F5` continues, `Shift+F5` stops.

## Terminal

`` Ctrl+` `` (the key left of `1`) opens a terminal in the project's folder. As you type, Absinthe suggests subcommands,
options, scripts, branches and paths; `Ctrl+Space` asks for them. Choose the shell of new terminals, and turn off the
suggestions or the shell integration, in *Settings › Terminal*.

`Shift+Enter` starts a new line without sending, in the programs that accept it (agents, for one).

When a program in the terminal uses the mouse, hold `Shift` to select text instead.
